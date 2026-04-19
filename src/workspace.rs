//! Monorepo workspace discovery.
//!
//! Supports the major JS monorepo layouts:
//!   - **pnpm** — `pnpm-workspace.yaml#packages`
//!   - **npm / yarn / bun** — `package.json#workspaces` (array or `{packages}`)
//!   - **Lerna** — `lerna.json#packages`
//!   - **Nx legacy** — `workspace.json#projects`
//!   - **Nx modern** — every directory containing a `project.json`
//!
//! Each discovered workspace gets its own `CompilerConfig`, so files in
//! different apps of the same monorepo can have different compiler states.

use anyhow::Result;
use globset::{Glob, GlobSetBuilder};
use std::path::{Path, PathBuf};

use crate::config::{self, CompilerConfig};

#[derive(Debug, Clone)]
pub struct Workspace {
    pub name: String,
    pub path: PathBuf,
    pub compiler: CompilerConfig,
}

pub struct ConfigResolver {
    root_cfg: CompilerConfig,
    /// Sorted deepest-path-first so longest-prefix wins.
    workspaces: Vec<Workspace>,
}

impl ConfigResolver {
    pub fn new(root_cfg: CompilerConfig, mut workspaces: Vec<Workspace>) -> Self {
        workspaces.sort_by(|a, b| b.path.as_os_str().len().cmp(&a.path.as_os_str().len()));
        Self {
            root_cfg,
            workspaces,
        }
    }

    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    pub fn resolve(&self, file_path: &Path) -> &CompilerConfig {
        for w in &self.workspaces {
            if file_path.starts_with(&w.path) {
                return &w.compiler;
            }
        }
        &self.root_cfg
    }
}

/// Discover and resolve compiler config for every workspace under `root`.
/// Returns an empty Vec when there is no workspace marker (single-package repo).
pub fn discover(root: &Path) -> Result<Vec<Workspace>> {
    let mut paths: Vec<PathBuf> = Vec::new();

    // 1. Glob-based layouts: pnpm, npm/yarn/bun, lerna.
    let globs = collect_workspace_globs(root);
    if !globs.is_empty() {
        paths.extend(expand_globs(root, &globs));
    }

    // 2. Nx legacy — explicit project paths in workspace.json.
    if let Ok(text) = std::fs::read_to_string(root.join("workspace.json")) {
        for rel in parse_nx_workspace_projects(&text) {
            let abs = root.join(&rel);
            if abs.is_dir() {
                paths.push(abs);
            }
        }
    }

    // 3. Nx modern — any directory that ships a project.json.
    paths.extend(find_nx_project_dirs(root));

    // Dedupe paths discovered via multiple mechanisms.
    paths.sort();
    paths.dedup();

    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let compiler = match config::detect(&path, None) {
            Ok(c) => c,
            Err(_) => continue,
        };
        out.push(Workspace {
            name: read_workspace_name(&path),
            path,
            compiler,
        });
    }
    Ok(out)
}

fn collect_workspace_globs(root: &Path) -> Vec<String> {
    let mut globs = Vec::new();

    if let Ok(text) = std::fs::read_to_string(root.join("pnpm-workspace.yaml")) {
        globs.extend(parse_pnpm_workspace(&text));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        globs.extend(parse_package_workspaces(&text));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("lerna.json")) {
        globs.extend(parse_lerna_packages(&text));
    }

    globs
}

fn parse_package_workspaces(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return out;
    };
    let Some(ws) = json.get("workspaces") else {
        return out;
    };
    let arr = ws.as_array().or_else(|| {
        ws.as_object()
            .and_then(|o| o.get("packages"))
            .and_then(|v| v.as_array())
    });
    if let Some(arr) = arr {
        for v in arr {
            if let Some(s) = v.as_str() {
                out.push(s.to_string());
            }
        }
    }
    out
}

fn parse_lerna_packages(text: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return vec![];
    };
    json.get("packages")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Nx legacy `workspace.json` — `projects` is an object whose values are
/// either a string path or `{ "root": "...", ... }`.
fn parse_nx_workspace_projects(text: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return vec![];
    };
    let Some(projects) = json.get("projects").and_then(|v| v.as_object()) else {
        return vec![];
    };
    projects
        .values()
        .filter_map(|val| {
            if let Some(s) = val.as_str() {
                Some(s.to_string())
            } else {
                val.get("root").and_then(|v| v.as_str()).map(str::to_string)
            }
        })
        .collect()
}

fn find_nx_project_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .max_depth(Some(6))
        .hidden(false)
        .build();
    for entry in walker.flatten() {
        let path = entry.path();
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        if path.file_name().is_some_and(|n| n == "project.json") {
            if let Some(parent) = path.parent() {
                if parent != root {
                    out.push(parent.to_path_buf());
                }
            }
        }
    }
    out
}

/// Dirt-simple pnpm-workspace.yaml parser — handles the single `packages:`
/// list of strings. We avoid pulling in a YAML dependency for this one file.
fn parse_pnpm_workspace(text: &str) -> Vec<String> {
    let mut in_packages = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let stripped = line.trim_start();
        // Skip comments and blank lines.
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) && !line.starts_with('-') {
            // top-level key
            in_packages = stripped.starts_with("packages:");
            continue;
        }
        if in_packages {
            if let Some(rest) = stripped.strip_prefix('-') {
                let v = rest
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'')
                    .to_string();
                if !v.is_empty() {
                    out.push(v);
                }
            }
        }
    }
    out
}

fn expand_globs(root: &Path, globs: &[String]) -> Vec<PathBuf> {
    let mut builder = GlobSetBuilder::new();
    let mut negations = GlobSetBuilder::new();
    for g in globs {
        let (clean, is_neg) = if let Some(stripped) = g.strip_prefix('!') {
            (stripped, true)
        } else {
            (g.as_str(), false)
        };
        let clean = clean.trim_start_matches("./").trim_end_matches('/');
        if let Ok(glob) = Glob::new(clean) {
            if is_neg {
                negations.add(glob);
            } else {
                builder.add(glob);
            }
        }
    }
    let Ok(set) = builder.build() else {
        return vec![];
    };
    let negs = negations
        .build()
        .unwrap_or_else(|_| globset::GlobSet::empty());

    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .max_depth(Some(5))
        .hidden(false)
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        if !set.is_match(rel) || negs.is_match(rel) {
            continue;
        }
        if entry.path().join("package.json").is_file()
            || entry.path().join("project.json").is_file()
        {
            out.push(entry.path().to_path_buf());
        }
    }
    out
}

fn read_workspace_name(path: &Path) -> String {
    for marker in ["package.json", "project.json"] {
        if let Ok(text) = std::fs::read_to_string(path.join(marker)) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(name) = json.get("name").and_then(|v| v.as_str()) {
                    return name.to_string();
                }
            }
        }
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pnpm_workspace_yaml() {
        let src = "packages:\n  - apps/*\n  - 'packages/*'\n  - \"libs/*\"\n";
        let globs = parse_pnpm_workspace(src);
        assert_eq!(globs, vec!["apps/*", "packages/*", "libs/*"]);
    }

    #[test]
    fn pnpm_yaml_ignores_other_top_level_keys() {
        let src = "shamefully-hoist: true\npackages:\n  - apps/*\nother: 1\n";
        let globs = parse_pnpm_workspace(src);
        assert_eq!(globs, vec!["apps/*"]);
    }

    #[test]
    fn parses_package_json_workspaces_array() {
        let src = r#"{"workspaces": ["apps/*", "packages/*"]}"#;
        assert_eq!(
            parse_package_workspaces(src),
            vec!["apps/*".to_string(), "packages/*".to_string()]
        );
    }

    #[test]
    fn parses_package_json_workspaces_object() {
        let src = r#"{"workspaces": {"packages": ["apps/*"], "nohoist": ["**/foo"]}}"#;
        assert_eq!(parse_package_workspaces(src), vec!["apps/*".to_string()]);
    }

    #[test]
    fn parses_lerna_packages() {
        let src = r#"{"version": "0.0.0", "packages": ["apps/*", "libs/*"]}"#;
        assert_eq!(
            parse_lerna_packages(src),
            vec!["apps/*".to_string(), "libs/*".to_string()]
        );
    }

    #[test]
    fn parses_nx_workspace_string_and_object_forms() {
        let src = r#"{
          "version": 2,
          "projects": {
            "app-a": "apps/a",
            "lib-b": { "root": "libs/b", "sourceRoot": "libs/b/src" }
          }
        }"#;
        let mut out = parse_nx_workspace_projects(src);
        out.sort();
        assert_eq!(out, vec!["apps/a".to_string(), "libs/b".to_string()]);
    }

    #[test]
    fn nx_workspace_without_projects_is_empty() {
        assert!(parse_nx_workspace_projects(r#"{"version":2}"#).is_empty());
    }
}
