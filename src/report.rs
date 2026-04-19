use anyhow::Result;
use chrono::Utc;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::CompilerConfig;
use crate::workspace::Workspace;

#[derive(Debug, Serialize)]
pub struct Report {
    pub version: &'static str,
    #[serde(rename = "scannedAt")]
    pub scanned_at: String,
    pub project: ProjectInfo,
    pub summary: Summary,
    pub files: Vec<FileReport>,
}

#[derive(Debug, Serialize)]
pub struct ProjectInfo {
    pub root: PathBuf,
    pub compiler: CompilerConfig,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<WorkspaceReport>,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceReport {
    pub name: String,
    pub path: String,
    pub compiler: CompilerConfig,
    #[serde(rename = "filesScanned")]
    pub files_scanned: usize,
    #[serde(rename = "componentsFound")]
    pub components_found: usize,
    #[serde(rename = "byStatus")]
    pub by_status: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct Summary {
    #[serde(rename = "filesScanned")]
    pub files_scanned: usize,
    #[serde(rename = "componentsFound")]
    pub components_found: usize,
    #[serde(rename = "byStatus")]
    pub by_status: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct FileReport {
    pub path: String,
    #[serde(skip)]
    pub absolute_path: PathBuf,
    #[serde(rename = "fileDirective", skip_serializing_if = "Option::is_none")]
    pub file_directive: Option<String>,
    pub components: Vec<ComponentReport>,
}

#[derive(Debug, Serialize)]
pub struct ComponentReport {
    pub name: String,
    pub kind: ComponentKind,
    pub loc: Location,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directive: Option<String>,
    #[serde(rename = "manualMemo")]
    pub manual_memo: ManualMemo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deep: Option<DeepResult>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ComponentKind {
    Function,
    Arrow,
    ReactMemo,
    ForwardRef,
    Hook,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Enabled,
    OptedOutFile,
    OptedOutComponent,
    OptedInComponent,
    DisabledProject,
    BailedOut,
}

impl Status {
    pub fn as_key(&self) -> &'static str {
        match self {
            Status::Enabled => "enabled",
            Status::OptedOutFile => "opted-out-file",
            Status::OptedOutComponent => "opted-out-component",
            Status::OptedInComponent => "opted-in-component",
            Status::DisabledProject => "disabled-project",
            Status::BailedOut => "bailed-out",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Location {
    pub start: LineCol,
    pub end: LineCol,
}

#[derive(Debug, Serialize)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
}

#[derive(Debug, Default, Serialize)]
pub struct ManualMemo {
    #[serde(rename = "useMemo")]
    pub use_memo: u32,
    #[serde(rename = "useCallback")]
    pub use_callback: u32,
    #[serde(rename = "reactMemo")]
    pub react_memo: bool,
}

#[derive(Debug, Serialize)]
pub struct DeepResult {
    pub compiled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn build(
    root: &Path,
    compiler: CompilerConfig,
    workspaces: &[Workspace],
    files: Vec<FileReport>,
) -> Report {
    let components_found: usize = files.iter().map(|f| f.components.len()).sum();
    let mut by_status = empty_status_map();
    for f in &files {
        for c in &f.components {
            *by_status.entry(c.status.as_key().to_string()).or_insert(0) += 1;
        }
    }

    let workspace_reports: Vec<WorkspaceReport> = workspaces
        .iter()
        .map(|w| {
            let ws_files: Vec<&FileReport> = files
                .iter()
                .filter(|f| f.absolute_path.starts_with(&w.path))
                .collect();
            let comp_count: usize = ws_files.iter().map(|f| f.components.len()).sum();
            let mut stats = empty_status_map();
            for f in &ws_files {
                for c in &f.components {
                    *stats.entry(c.status.as_key().to_string()).or_insert(0) += 1;
                }
            }
            let rel = w
                .path
                .strip_prefix(root)
                .unwrap_or(&w.path)
                .to_string_lossy()
                .replace('\\', "/");
            WorkspaceReport {
                name: w.name.clone(),
                path: if rel.is_empty() { ".".into() } else { rel },
                compiler: w.compiler.clone(),
                files_scanned: ws_files.len(),
                components_found: comp_count,
                by_status: stats,
            }
        })
        .collect();

    Report {
        version: "1",
        scanned_at: Utc::now().to_rfc3339(),
        project: ProjectInfo {
            root: root.to_path_buf(),
            compiler,
            workspaces: workspace_reports,
        },
        summary: Summary {
            files_scanned: files.len(),
            components_found,
            by_status,
        },
        files,
    }
}

fn empty_status_map() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for s in [
        Status::Enabled,
        Status::OptedOutFile,
        Status::OptedOutComponent,
        Status::OptedInComponent,
        Status::DisabledProject,
        Status::BailedOut,
    ] {
        m.insert(s.as_key().to_string(), 0);
    }
    m
}

pub fn render_json(report: &Report) -> Result<String> {
    Ok(serde_json::to_string_pretty(report)?)
}

pub fn render_text(report: &Report) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    writeln!(
        out,
        "React Compiler scan — {} files, {} components",
        report.summary.files_scanned, report.summary.components_found
    )
    .ok();
    writeln!(
        out,
        "Compiler: enabled={} mode={:?} config={}",
        report.project.compiler.enabled,
        report.project.compiler.mode,
        report
            .project
            .compiler
            .source
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".into())
    )
    .ok();
    writeln!(out).ok();
    writeln!(out, "Summary:").ok();
    for (status, count) in &report.summary.by_status {
        writeln!(out, "  {:<22} {}", status, count).ok();
    }
    writeln!(out).ok();
    for f in &report.files {
        writeln!(out, "{}", f.path).ok();
        if let Some(d) = &f.file_directive {
            writeln!(out, "  file directive: {}", d).ok();
        }
        for c in &f.components {
            writeln!(
                out,
                "  {}:{}  {:?}  {}={}  [useMemo:{} useCallback:{} React.memo:{}]",
                c.loc.start.line,
                c.loc.start.col,
                c.kind,
                c.name,
                c.status.as_key(),
                c.manual_memo.use_memo,
                c.manual_memo.use_callback,
                c.manual_memo.react_memo
            )
            .ok();
            if let Some(deep) = &c.deep {
                if !deep.compiled {
                    writeln!(
                        out,
                        "     bail-out: {}",
                        deep.reason.as_deref().unwrap_or("(no reason)")
                    )
                    .ok();
                }
            }
        }
    }
    out
}

/// Drop components that are compiled and show no manual memoization —
/// those are not actionable for an AI agent or a human reviewer.
pub fn filter_issues_only(files: &mut Vec<FileReport>) {
    for f in files.iter_mut() {
        f.components.retain(is_actionable);
    }
    files.retain(|f| !f.components.is_empty() || f.file_directive.is_some());
}

fn is_actionable(c: &ComponentReport) -> bool {
    if c.status != Status::Enabled {
        return true;
    }
    let has_manual =
        c.manual_memo.use_memo > 0 || c.manual_memo.use_callback > 0 || c.manual_memo.react_memo;
    if has_manual {
        return true;
    }
    if let Some(deep) = &c.deep {
        if !deep.compiled {
            return true;
        }
    }
    false
}

/// Minimal JSON view optimized for token-efficient consumption by AI agents.
/// Drops per-component locations and unused fields; keeps only stats + issues.
pub fn render_summary_json(report: &Report, max_issues: usize) -> Result<String> {
    #[derive(Serialize)]
    struct CompactCompiler {
        enabled: bool,
        mode: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    }
    #[derive(Serialize)]
    struct Issue<'a> {
        file: &'a str,
        component: &'a str,
        line: u32,
        status: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        directive: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        bailout: Option<&'a str>,
        #[serde(rename = "useMemo", skip_serializing_if = "is_zero")]
        use_memo: u32,
        #[serde(rename = "useCallback", skip_serializing_if = "is_zero")]
        use_callback: u32,
        #[serde(rename = "reactMemo", skip_serializing_if = "is_false")]
        react_memo: bool,
    }
    #[derive(Serialize)]
    struct CompactWorkspace<'a> {
        name: &'a str,
        path: &'a str,
        enabled: bool,
        mode: String,
        stats: &'a BTreeMap<String, usize>,
        #[serde(rename = "componentsFound")]
        components_found: usize,
    }
    #[derive(Serialize)]
    struct Summary<'a> {
        compiler: CompactCompiler,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        workspaces: Vec<CompactWorkspace<'a>>,
        stats: &'a BTreeMap<String, usize>,
        #[serde(rename = "filesScanned")]
        files_scanned: usize,
        #[serde(rename = "componentsFound")]
        components_found: usize,
        issues: Vec<Issue<'a>>,
        #[serde(rename = "issuesTruncated", skip_serializing_if = "is_false")]
        truncated: bool,
    }

    let mut issues: Vec<Issue> = Vec::new();
    let mut all_issues = 0usize;
    for f in &report.files {
        for c in &f.components {
            if !is_actionable(c) {
                continue;
            }
            all_issues += 1;
            if issues.len() >= max_issues {
                continue;
            }
            issues.push(Issue {
                file: &f.path,
                component: &c.name,
                line: c.loc.start.line,
                status: c.status.as_key(),
                directive: c.directive.as_deref(),
                bailout: c.deep.as_ref().and_then(|d| d.reason.as_deref()),
                use_memo: c.manual_memo.use_memo,
                use_callback: c.manual_memo.use_callback,
                react_memo: c.manual_memo.react_memo,
            });
        }
    }

    let workspaces: Vec<CompactWorkspace> = report
        .project
        .workspaces
        .iter()
        .map(|w| CompactWorkspace {
            name: &w.name,
            path: &w.path,
            enabled: w.compiler.enabled,
            mode: format!("{:?}", w.compiler.mode).to_lowercase(),
            stats: &w.by_status,
            components_found: w.components_found,
        })
        .collect();

    let summary = Summary {
        compiler: CompactCompiler {
            enabled: report.project.compiler.enabled,
            mode: format!("{:?}", report.project.compiler.mode).to_lowercase(),
            source: report
                .project
                .compiler
                .source
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        },
        workspaces,
        stats: &report.summary.by_status,
        files_scanned: report.summary.files_scanned,
        components_found: report.summary.components_found,
        truncated: all_issues > max_issues,
        issues,
    };
    Ok(serde_json::to_string(&summary)?)
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// Ultra-compact markdown for AI consumption: 1 line per issue, no boilerplate.
pub fn render_ai_markdown(report: &Report, max_issues: usize) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let c = &report.project.compiler;
    let label = if report.project.workspaces.is_empty() {
        "compiler"
    } else {
        "compiler(root)"
    };
    writeln!(
        out,
        "{label}: enabled={} mode={:?} source={}",
        c.enabled,
        c.mode,
        c.source
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "none".into())
    )
    .ok();

    if !report.project.workspaces.is_empty() {
        writeln!(out, "workspaces: {}", report.project.workspaces.len()).ok();
        for w in &report.project.workspaces {
            write!(
                out,
                "  {} [{}] enabled={} mode={:?} {}f {}c",
                w.path,
                w.name,
                w.compiler.enabled,
                w.compiler.mode,
                w.files_scanned,
                w.components_found
            )
            .ok();
            for (k, v) in &w.by_status {
                if *v > 0 {
                    write!(out, " {}={}", k, v).ok();
                }
            }
            writeln!(out).ok();
        }
    }

    write!(
        out,
        "stats: {}f {}c |",
        report.summary.files_scanned, report.summary.components_found
    )
    .ok();
    for (k, v) in &report.summary.by_status {
        if *v > 0 {
            write!(out, " {}={}", k, v).ok();
        }
    }
    writeln!(out).ok();

    let mut all: Vec<(&FileReport, &ComponentReport)> = report
        .files
        .iter()
        .flat_map(|f| f.components.iter().map(move |c| (f, c)))
        .filter(|(_, c)| is_actionable(c))
        .collect();
    // Prioritize non-enabled statuses first (opt-outs, bailouts).
    all.sort_by_key(|(_, c)| match c.status {
        Status::BailedOut => 0,
        Status::OptedOutFile | Status::OptedOutComponent => 1,
        Status::DisabledProject => 2,
        Status::OptedInComponent => 3,
        Status::Enabled => 4,
    });

    let total = all.len();
    if total == 0 {
        writeln!(out, "issues: none").ok();
        return out;
    }
    writeln!(
        out,
        "issues: {}{}",
        total,
        if total > max_issues {
            " (truncated)"
        } else {
            ""
        }
    )
    .ok();
    for (f, c) in all.iter().take(max_issues) {
        write!(
            out,
            "  {}:{} {} [{}]",
            f.path,
            c.loc.start.line,
            c.name,
            c.status.as_key()
        )
        .ok();
        if c.manual_memo.use_memo > 0 {
            write!(out, " useMemo={}", c.manual_memo.use_memo).ok();
        }
        if c.manual_memo.use_callback > 0 {
            write!(out, " useCallback={}", c.manual_memo.use_callback).ok();
        }
        if c.manual_memo.react_memo {
            write!(out, " React.memo").ok();
        }
        if let Some(deep) = &c.deep {
            if let Some(r) = &deep.reason {
                write!(out, " bailout=\"{}\"", r).ok();
            }
        }
        writeln!(out).ok();
    }
    out
}

pub fn render_markdown(report: &Report) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    writeln!(out, "# React Compiler Report").ok();
    writeln!(
        out,
        "\nScanned at `{}` — {} files, {} components\n",
        report.scanned_at, report.summary.files_scanned, report.summary.components_found
    )
    .ok();
    writeln!(
        out,
        "Compiler enabled: **{}** (mode: `{:?}`)\n",
        report.project.compiler.enabled, report.project.compiler.mode
    )
    .ok();

    writeln!(out, "## Summary\n").ok();
    writeln!(out, "| Status | Count |\n|---|---|").ok();
    for (status, count) in &report.summary.by_status {
        writeln!(out, "| `{}` | {} |", status, count).ok();
    }

    writeln!(out, "\n## Components\n").ok();
    writeln!(
        out,
        "| File | Component | Kind | Status | useMemo | useCallback | React.memo |\n|---|---|---|---|---|---|---|"
    )
    .ok();
    for f in &report.files {
        for c in &f.components {
            writeln!(
                out,
                "| `{}:{}` | `{}` | {:?} | `{}` | {} | {} | {} |",
                f.path,
                c.loc.start.line,
                c.name,
                c.kind,
                c.status.as_key(),
                c.manual_memo.use_memo,
                c.manual_memo.use_callback,
                if c.manual_memo.react_memo {
                    "yes"
                } else {
                    "no"
                }
            )
            .ok();
        }
    }
    out
}
