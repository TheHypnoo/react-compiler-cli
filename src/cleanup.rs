//! Cleanup pass — proposes removal of `useMemo` / `useCallback` wrappers that
//! the React Compiler makes redundant. Only emits suggestions for call sites
//! where the rewrite is trivially safe: replace the call expression with the
//! source text of its first argument (or the argument's single return expr).

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::{CompilerConfig, Mode};

#[derive(Debug, Serialize, Clone)]
pub struct Hunk {
    pub file: String,
    #[serde(skip)]
    pub absolute_path: PathBuf,
    pub component: String,
    pub line: u32,
    pub kind: HunkKind,
    pub original: String,
    pub replacement: String,
    #[serde(skip)]
    pub start: u32,
    #[serde(skip)]
    pub end: u32,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum HunkKind {
    UseMemo,
    UseCallback,
}

pub fn scan_file(path: &Path, root: &Path, cfg: &CompilerConfig) -> Result<Vec<Hunk>> {
    if !compiler_on(cfg) {
        return Ok(vec![]);
    }
    let source = std::fs::read_to_string(path)
        .with_context(|| format!("read {}", path.display()))?;
    let source_type =
        SourceType::from_path(path).unwrap_or_else(|_| SourceType::default().with_jsx(true));
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, &source, source_type).parse();
    if parsed.panicked {
        return Ok(vec![]);
    }
    if file_opted_out(&parsed.program.directives) {
        return Ok(vec![]);
    }

    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let line_index = LineIndex::new(&source);
    let mut out = Vec::new();
    for stmt in &parsed.program.body {
        visit_stmt(stmt, &source, &rel, path, &line_index, &mut out);
    }
    Ok(out)
}

fn compiler_on(cfg: &CompilerConfig) -> bool {
    cfg.enabled && matches!(cfg.mode, Mode::Infer | Mode::All | Mode::Unknown)
}

fn file_opted_out(dirs: &[Directive]) -> bool {
    dirs.iter().any(|d| {
        let v = d.expression.value.as_str();
        v == "use no memo" || v == "use no forget"
    })
}

fn is_component_or_hook_name(name: &str) -> bool {
    let mut it = name.chars();
    match (it.next(), it.next(), it.next(), it.next()) {
        (Some('u'), Some('s'), Some('e'), Some(c))
            if c.is_ascii_uppercase() || c.is_ascii_digit() =>
        {
            true
        }
        (Some(c), _, _, _) if c.is_ascii_uppercase() => true,
        _ => false,
    }
}

fn visit_stmt(
    stmt: &Statement,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    match stmt {
        Statement::FunctionDeclaration(f) => visit_function(f, None, source, rel, abs, li, out),
        Statement::VariableDeclaration(v) => {
            for d in &v.declarations {
                visit_declarator(d, source, rel, abs, li, out);
            }
        }
        Statement::ExportNamedDeclaration(e) => {
            if let Some(d) = &e.declaration {
                visit_decl(d, source, rel, abs, li, out);
            }
        }
        Statement::ExportDefaultDeclaration(e) => {
            if let ExportDefaultDeclarationKind::FunctionDeclaration(f) = &e.declaration {
                visit_function(f, None, source, rel, abs, li, out);
            }
        }
        _ => {}
    }
}

fn visit_decl(
    d: &Declaration,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    match d {
        Declaration::FunctionDeclaration(f) => visit_function(f, None, source, rel, abs, li, out),
        Declaration::VariableDeclaration(v) => {
            for d in &v.declarations {
                visit_declarator(d, source, rel, abs, li, out);
            }
        }
        _ => {}
    }
}

fn visit_declarator(
    d: &VariableDeclarator,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    let BindingPattern::BindingIdentifier(id) = &d.id else {
        return;
    };
    let name = id.name.as_str().to_string();
    if !is_component_or_hook_name(&name) {
        return;
    }
    let Some(init) = &d.init else { return; };
    match init {
        Expression::ArrowFunctionExpression(arrow) => {
            if file_opted_out(&arrow.body.directives) {
                return;
            }
            scan_body(&arrow.body, &name, source, rel, abs, li, out);
        }
        Expression::FunctionExpression(f) => {
            if let Some(body) = &f.body {
                if file_opted_out(&body.directives) {
                    return;
                }
                scan_body(body, &name, source, rel, abs, li, out);
            }
        }
        Expression::CallExpression(call) => {
            for arg in &call.arguments {
                let Some(inner) = argument_as_expression(arg) else { continue };
                match inner {
                    Expression::ArrowFunctionExpression(arrow) => {
                        if file_opted_out(&arrow.body.directives) {
                            return;
                        }
                        scan_body(&arrow.body, &name, source, rel, abs, li, out);
                    }
                    Expression::FunctionExpression(f) => {
                        if let Some(body) = &f.body {
                            if file_opted_out(&body.directives) {
                                return;
                            }
                            scan_body(body, &name, source, rel, abs, li, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn visit_function(
    f: &Function,
    name_hint: Option<String>,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    let name = name_hint
        .or_else(|| f.id.as_ref().map(|i| i.name.as_str().to_string()))
        .unwrap_or_default();
    if !is_component_or_hook_name(&name) {
        return;
    }
    let Some(body) = &f.body else { return };
    if file_opted_out(&body.directives) {
        return;
    }
    scan_body(body, &name, source, rel, abs, li, out);
}

fn scan_body(
    body: &FunctionBody,
    component: &str,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    for stmt in &body.statements {
        scan_stmt(stmt, component, source, rel, abs, li, out);
    }
}

fn scan_stmt(
    stmt: &Statement,
    component: &str,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    match stmt {
        Statement::ExpressionStatement(e) => {
            scan_expr(&e.expression, component, source, rel, abs, li, out)
        }
        Statement::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let Some(init) = &d.init {
                    scan_expr(init, component, source, rel, abs, li, out);
                }
            }
        }
        Statement::ReturnStatement(r) => {
            if let Some(a) = &r.argument {
                scan_expr(a, component, source, rel, abs, li, out);
            }
        }
        Statement::BlockStatement(b) => {
            for s in &b.body {
                scan_stmt(s, component, source, rel, abs, li, out);
            }
        }
        Statement::IfStatement(i) => {
            scan_stmt(&i.consequent, component, source, rel, abs, li, out);
            if let Some(a) = &i.alternate {
                scan_stmt(a, component, source, rel, abs, li, out);
            }
        }
        _ => {}
    }
}

fn scan_expr(
    expr: &Expression,
    component: &str,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
    out: &mut Vec<Hunk>,
) {
    if let Expression::CallExpression(call) = expr {
        if let Expression::Identifier(id) = &call.callee {
            let name = id.name.as_str();
            if name == "useMemo" || name == "useCallback" {
                if let Some(h) = build_hunk(call, name, component, source, rel, abs, li) {
                    out.push(h);
                }
                return;
            }
        }
        for arg in &call.arguments {
            if let Some(inner) = argument_as_expression(arg) {
                scan_expr(inner, component, source, rel, abs, li, out);
            }
        }
    }
}

fn build_hunk(
    call: &CallExpression,
    hook_name: &str,
    component: &str,
    source: &str,
    rel: &str,
    abs: &Path,
    li: &LineIndex,
) -> Option<Hunk> {
    let first = call.arguments.first()?;
    let first_expr = argument_as_expression(first)?;
    let original = slice(source, call.span.start, call.span.end)?.to_string();

    let replacement = match hook_name {
        "useMemo" => match first_expr {
            Expression::ArrowFunctionExpression(arrow) => {
                if arrow.expression {
                    if let Some(Statement::ExpressionStatement(e)) = arrow.body.statements.first() {
                        slice_span(source, e.expression.span())?
                    } else {
                        return None;
                    }
                } else {
                    let stmts = &arrow.body.statements;
                    if stmts.len() != 1 {
                        return None;
                    }
                    if let Statement::ReturnStatement(ret) = &stmts[0] {
                        let arg = ret.argument.as_ref()?;
                        slice_span(source, arg.span())?
                    } else {
                        return None;
                    }
                }
            }
            _ => return None,
        },
        "useCallback" => slice_span(source, first_expr.span())?,
        _ => return None,
    };

    let (line, _) = li.offset_to_line_col(call.span.start);
    let kind = if hook_name == "useMemo" {
        HunkKind::UseMemo
    } else {
        HunkKind::UseCallback
    };
    Some(Hunk {
        file: rel.to_string(),
        absolute_path: abs.to_path_buf(),
        component: component.to_string(),
        line,
        kind,
        original,
        replacement,
        start: call.span.start,
        end: call.span.end,
    })
}

fn slice(source: &str, start: u32, end: u32) -> Option<&str> {
    source.get(start as usize..end as usize)
}

fn slice_span(source: &str, span: Span) -> Option<String> {
    slice(source, span.start, span.end).map(|s| s.to_string())
}

fn argument_as_expression<'a, 'b>(
    arg: &'b Argument<'a>,
) -> Option<&'b Expression<'a>> {
    match arg {
        Argument::SpreadElement(_) => None,
        other => Some(unsafe { &*(other as *const _ as *const Expression<'a>) }),
    }
}

/// Apply hunks in-place. Verifies the source still matches each hunk's
/// `original` before replacing. Returns (files_modified, hunks_applied).
pub fn apply(hunks: &[Hunk]) -> Result<(usize, usize)> {
    let mut by_file: HashMap<PathBuf, Vec<&Hunk>> = HashMap::new();
    for h in hunks {
        by_file.entry(h.absolute_path.clone()).or_default().push(h);
    }
    let mut files = 0usize;
    let mut applied = 0usize;
    for (path, mut hunks) in by_file {
        // Descending by start so splicing doesn't shift remaining offsets.
        hunks.sort_by_key(|h| std::cmp::Reverse(h.start));
        let mut source = std::fs::read_to_string(&path)
            .with_context(|| format!("read {}", path.display()))?;
        let mut changed = false;
        for h in &hunks {
            let (start, end) = (h.start as usize, h.end as usize);
            if source.get(start..end).is_some_and(|s| s == h.original) {
                source.replace_range(start..end, &h.replacement);
                applied += 1;
                changed = true;
            }
        }
        if changed {
            std::fs::write(&path, source)
                .with_context(|| format!("write {}", path.display()))?;
            files += 1;
        }
    }
    Ok((files, applied))
}

pub fn render_text(hunks: &[Hunk]) -> String {
    use std::collections::BTreeMap;
    use std::fmt::Write;
    let mut by_file: BTreeMap<&str, Vec<&Hunk>> = BTreeMap::new();
    for h in hunks {
        by_file.entry(h.file.as_str()).or_default().push(h);
    }
    let mut out = String::new();
    writeln!(
        out,
        "{} suggestion(s) across {} file(s)",
        hunks.len(),
        by_file.len()
    )
    .ok();
    for (file, hs) in &by_file {
        writeln!(out, "\n{}", file).ok();
        for h in hs {
            writeln!(
                out,
                "  L{:<4} {:?}  {}  → {}",
                h.line,
                h.kind,
                h.component,
                summarize_replacement(&h.replacement),
            )
            .ok();
        }
    }
    out
}

fn summarize_replacement(s: &str) -> String {
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.len() > 60 {
        format!("{}…", &collapsed[..60])
    } else {
        collapsed
    }
}

// ---- Line index (duplicated from analyzer/location.rs; kept local to avoid
// widening the analyzer's public surface) ----

struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    fn new(source: &str) -> Self {
        let mut starts = vec![0u32];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                starts.push((i + 1) as u32);
            }
        }
        Self { line_starts: starts }
    }
    fn offset_to_line_col(&self, offset: u32) -> (u32, u32) {
        let idx = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        (
            (idx + 1) as u32,
            offset - self.line_starts[idx] + 1,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_on() -> CompilerConfig {
        CompilerConfig {
            enabled: true,
            mode: Mode::Infer,
            source: None,
            sources: vec![],
        }
    }

    fn scan_with(source: &str, cfg: &CompilerConfig, name: &str) -> Vec<Hunk> {
        use std::io::Write;
        let tmp = std::env::temp_dir().join(format!(
            "cleanup-test-{}-{}.tsx",
            std::process::id(),
            name,
        ));
        {
            let mut f = std::fs::File::create(&tmp).unwrap();
            f.write_all(source.as_bytes()).unwrap();
        }
        let hunks = scan_file(&tmp, tmp.parent().unwrap(), cfg).unwrap();
        std::fs::remove_file(&tmp).ok();
        hunks
    }

    fn scan(source: &str, name: &str) -> Vec<Hunk> {
        scan_with(source, &cfg_on(), name)
    }

    #[test]
    fn unwraps_concise_use_memo() {
        let src = "export function Foo(){ const x = useMemo(() => a + b, [a, b]); return <p/>; }";
        let h = scan(src, "concise-memo");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, HunkKind::UseMemo);
        assert_eq!(h[0].replacement, "a + b");
    }

    #[test]
    fn unwraps_block_use_memo_with_single_return() {
        let src = "export function Foo(){ const x = useMemo(() => { return a * 2; }, []); return <p/>; }";
        let h = scan(src, "block-memo");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].replacement, "a * 2");
    }

    #[test]
    fn skips_use_memo_with_multiple_statements() {
        let src = "export function Foo(){ const x = useMemo(() => { const a = 1; return a; }, []); return <p/>; }";
        let h = scan(src, "multi-stmt");
        assert!(h.is_empty(), "got hunks: {:?}", h);
    }

    #[test]
    fn unwraps_use_callback_to_first_arg() {
        let src = "export function Foo(){ const onClick = useCallback(() => doThing(), [dep]); return <p/>; }";
        let h = scan(src, "use-callback");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, HunkKind::UseCallback);
        assert_eq!(h[0].replacement, "() => doThing()");
    }

    #[test]
    fn skips_when_compiler_off() {
        let src = "export function Foo(){ const x = useMemo(() => 1, []); return <p/>; }";
        let cfg = CompilerConfig {
            enabled: false,
            mode: Mode::Disabled,
            source: None,
            sources: vec![],
        };
        let hunks = scan_with(src, &cfg, "off");
        assert!(hunks.is_empty());
    }

    #[test]
    fn skips_when_file_opted_out() {
        let src = "\"use no memo\";\nexport function Foo(){ const x = useMemo(() => 1, []); return <p/>; }";
        assert!(scan(src, "opted-out").is_empty());
    }
}
