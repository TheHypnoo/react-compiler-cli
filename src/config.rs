use anyhow::{Context, Result};
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct CompilerConfig {
    pub enabled: bool,
    pub mode: Mode,
    #[serde(rename = "configFile", skip_serializing_if = "Option::is_none")]
    pub source: Option<PathBuf>,
    #[serde(rename = "sources")]
    pub sources: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// React Compiler infers which components/hooks to compile (default).
    Infer,
    /// Only React 19+ `component`/`hook` keyword declarations are compiled.
    Syntax,
    /// Only functions with `"use memo"` / `"use forget"` directive are compiled.
    Annotation,
    /// Every function is compiled.
    All,
    /// Compiler not configured.
    Disabled,
    /// Config detected but mode could not be determined.
    Unknown,
}

/// Detect React Compiler configuration in a project root.
pub fn detect(root: &Path, explicit: Option<&Path>) -> Result<CompilerConfig> {
    if let Some(explicit) = explicit {
        let text = fs::read_to_string(explicit)
            .with_context(|| format!("reading config file {}", explicit.display()))?;
        let (enabled, mode) = scan_source_for_compiler(&text);
        return Ok(CompilerConfig {
            enabled,
            mode,
            source: Some(explicit.to_path_buf()),
            sources: vec![explicit.to_path_buf()],
        });
    }

    let mut sources: Vec<PathBuf> = Vec::new();
    let mut enabled = false;
    let mut mode = Mode::Disabled;

    // 1. package.json dependencies: babel-plugin-react-compiler or react-compiler-runtime
    let pkg_json = root.join("package.json");
    if pkg_json.is_file() {
        if let Ok(text) = fs::read_to_string(&pkg_json) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                let sections = ["dependencies", "devDependencies", "peerDependencies"];
                let has_plugin = sections.iter().any(|k| {
                    json.get(*k)
                        .and_then(|v| v.as_object())
                        .map(|o| {
                            o.contains_key("babel-plugin-react-compiler")
                                || o.contains_key("react-compiler-runtime")
                        })
                        .unwrap_or(false)
                });
                if has_plugin {
                    enabled = true;
                    sources.push(pkg_json.clone());
                }
            }
        }
    }

    // 1b. Expo app.json / app.config.json → expo.experiments.reactCompiler
    for name in ["app.json", "app.config.json"] {
        let path = root.join(name);
        if !path.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            let enabled_here = json
                .pointer("/expo/experiments/reactCompiler")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if enabled_here {
                enabled = true;
                sources.push(path);
            }
        }
    }

    // 2. Config files (babel / vite / next)
    let candidates = [
        "babel.config.js",
        "babel.config.cjs",
        "babel.config.mjs",
        "babel.config.ts",
        "babel.config.json",
        ".babelrc",
        ".babelrc.js",
        ".babelrc.json",
        "vite.config.ts",
        "vite.config.js",
        "vite.config.mjs",
        "vite.config.cjs",
        "next.config.js",
        "next.config.mjs",
        "next.config.ts",
    ];

    for name in candidates {
        let path = root.join(name);
        if !path.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let (found, m) = scan_source_for_compiler(&text);
        if found {
            enabled = true;
            if mode == Mode::Disabled || mode == Mode::Unknown {
                mode = m;
            }
            sources.push(path);
        }
    }

    if enabled && mode == Mode::Disabled {
        mode = Mode::Infer;
    }

    let source = sources.first().cloned();
    Ok(CompilerConfig {
        enabled,
        mode,
        source,
        sources,
    })
}

/// Look for React Compiler fingerprints in a config source text.
/// Uses regex — sufficient for well-formed JS/TS configs.
fn scan_source_for_compiler(text: &str) -> (bool, Mode) {
    let plugin_re = Regex::new(r#"babel-plugin-react-compiler"#).unwrap();
    let next_experimental = Regex::new(r#"reactCompiler\s*:\s*(true|\{)"#).unwrap();
    let next_modern =
        Regex::new(r#"experimental\s*:\s*\{[^}]*reactCompiler\s*:\s*(true|\{)"#).unwrap();
    let expo_experiments =
        Regex::new(r#""?experiments"?\s*:\s*\{[^}]*"?reactCompiler"?\s*:\s*true"#).unwrap();
    let babel_preset_expo = Regex::new(r#"['"]?react-compiler['"]?\s*:\s*(true|\{)"#).unwrap();
    let compilation_mode =
        Regex::new(r#"compilationMode\s*:\s*["'](infer|syntax|annotation|all)["']"#).unwrap();

    let mut found = plugin_re.is_match(text)
        || next_experimental.is_match(text)
        || next_modern.is_match(text)
        || expo_experiments.is_match(text);

    // babel-preset-expo { 'react-compiler': true | { ... } }
    if !found && text.contains("babel-preset-expo") && babel_preset_expo.is_match(text) {
        found = true;
    }
    // Catch-all for other variants that reference the compiler in a plugin list.
    if !found && text.contains("react-compiler") && text.contains("plugins") {
        found = true;
    }

    let mode = if let Some(cap) = compilation_mode.captures(text) {
        match &cap[1] {
            "infer" => Mode::Infer,
            "syntax" => Mode::Syntax,
            "annotation" => Mode::Annotation,
            "all" => Mode::All,
            _ => Mode::Unknown,
        }
    } else if found {
        Mode::Infer
    } else {
        Mode::Disabled
    };

    (found, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_plugin_in_babel_config() {
        let src = r#"
            module.exports = {
                plugins: [["babel-plugin-react-compiler", { compilationMode: "annotation" }]]
            }
        "#;
        let (found, mode) = scan_source_for_compiler(src);
        assert!(found);
        assert_eq!(mode, Mode::Annotation);
    }

    #[test]
    fn detects_next_experimental() {
        let src = r#"
            const nextConfig = { experimental: { reactCompiler: true } };
            module.exports = nextConfig;
        "#;
        let (found, _mode) = scan_source_for_compiler(src);
        assert!(found);
    }

    #[test]
    fn absent_when_no_reference() {
        let src = r#"module.exports = { plugins: ['other-plugin'] };"#;
        let (found, mode) = scan_source_for_compiler(src);
        assert!(!found);
        assert_eq!(mode, Mode::Disabled);
    }

    #[test]
    fn detects_syntax_mode() {
        let src = r#"plugins: [["babel-plugin-react-compiler", { compilationMode: "syntax" }]]"#;
        let (found, mode) = scan_source_for_compiler(src);
        assert!(found);
        assert_eq!(mode, Mode::Syntax);
    }

    #[test]
    fn detects_expo_experiments() {
        let src = r#"{ "expo": { "experiments": { "reactCompiler": true } } }"#;
        let (found, _mode) = scan_source_for_compiler(src);
        assert!(found);
    }

    #[test]
    fn detects_babel_preset_expo_react_compiler() {
        let src = r#"presets: [['babel-preset-expo', { 'react-compiler': true }]]"#;
        let (found, _mode) = scan_source_for_compiler(src);
        assert!(found);
    }
}
