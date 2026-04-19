//! Static AST analysis to find React components and their React Compiler status.
//!
//! Uses oxc_parser to parse JS/TS/JSX/TSX and inspects declarations at the
//! top-level and inside exports, detecting:
//! - file-level and function-level "use no memo" / "use memo" directives
//! - React components (PascalCase functions that return JSX, plus React.memo /
//!   forwardRef / memo wrappers)
//! - manual memoization (useMemo, useCallback, React.memo)

mod components;
mod directives;
mod heuristics;
mod location;
mod memoization;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use std::path::Path;

use crate::config::{CompilerConfig, Mode};
use crate::report::{ComponentReport, FileReport, Status};

use components::collect_program_components;
use directives::{classify_directive, read_directive, DirectiveKind};
use location::LineIndex;

pub fn analyze_file(path: &Path, root: &Path, cfg: &CompilerConfig) -> Result<Option<FileReport>> {
    let source_text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let source_type =
        SourceType::from_path(path).unwrap_or_else(|_| SourceType::default().with_jsx(true));

    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source_text, source_type).parse();
    if parsed.panicked {
        anyhow::bail!("parser panicked");
    }

    let line_index = LineIndex::new(&source_text);
    let program = &parsed.program;

    let file_directive = read_directive(&program.directives);

    let mut components: Vec<ComponentReport> = Vec::new();
    collect_program_components(program, &mut components, &line_index);

    for component in &mut components {
        component.status = classify(cfg, file_directive.as_deref(), component);
    }

    let rel = path.strip_prefix(root).unwrap_or(path).to_path_buf();

    // Skip files with nothing interesting to report.
    if components.is_empty() && file_directive.is_none() {
        return Ok(None);
    }

    Ok(Some(FileReport {
        path: rel_to_string(&rel),
        absolute_path: path.to_path_buf(),
        file_directive,
        components,
    }))
}

fn rel_to_string(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn classify(cfg: &CompilerConfig, file_directive: Option<&str>, c: &ComponentReport) -> Status {
    if !cfg.enabled {
        return Status::DisabledProject;
    }
    let file_kind = file_directive.and_then(classify_directive);
    let comp_kind = c.directive.as_deref().and_then(classify_directive);

    if file_kind == Some(DirectiveKind::OptOut) {
        return Status::OptedOutFile;
    }
    if comp_kind == Some(DirectiveKind::OptOut) {
        return Status::OptedOutComponent;
    }
    match cfg.mode {
        Mode::Annotation | Mode::Syntax => {
            if matches!(
                comp_kind,
                Some(DirectiveKind::OptIn | DirectiveKind::GatedOptIn)
            ) {
                Status::OptedInComponent
            } else {
                Status::DisabledProject
            }
        }
        Mode::Infer | Mode::All | Mode::Unknown => Status::Enabled,
        Mode::Disabled => Status::DisabledProject,
    }
}

#[cfg(test)]
pub(crate) fn analyze_source(
    source: &str,
    is_tsx: bool,
    cfg: &CompilerConfig,
) -> (Option<String>, Vec<ComponentReport>) {
    let source_type = if is_tsx {
        SourceType::default().with_typescript(true).with_jsx(true)
    } else {
        SourceType::default().with_jsx(true)
    };
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    let line_index = LineIndex::new(source);
    let file_directive = read_directive(&parsed.program.directives);
    let mut components = Vec::new();
    collect_program_components(&parsed.program, &mut components, &line_index);
    for c in &mut components {
        c.status = classify(cfg, file_directive.as_deref(), c);
    }
    (file_directive, components)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CompilerConfig, Mode};
    use crate::report::ComponentKind;

    fn cfg_enabled(mode: Mode) -> CompilerConfig {
        CompilerConfig {
            enabled: true,
            mode,
            source: None,
            sources: vec![],
        }
    }
    fn cfg_disabled() -> CompilerConfig {
        CompilerConfig {
            enabled: false,
            mode: Mode::Disabled,
            source: None,
            sources: vec![],
        }
    }
    fn names(components: &[ComponentReport]) -> Vec<&str> {
        components.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn detects_function_declaration_component() {
        let src = "export function Hello(){ return <div/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(names(&comps), vec!["Hello"]);
        assert_eq!(comps[0].kind, ComponentKind::Function);
        assert_eq!(comps[0].status, Status::Enabled);
    }

    #[test]
    fn detects_arrow_component_const() {
        let src = "export const Widget = () => <span/>;";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(names(&comps), vec!["Widget"]);
        assert_eq!(comps[0].kind, ComponentKind::Arrow);
    }

    #[test]
    fn ignores_non_pascal_case_functions() {
        let src = "function helper() { return 1; } function Also(){ return <i/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(names(&comps), vec!["Also"]);
    }

    #[test]
    fn ignores_pascal_case_that_does_not_return_jsx() {
        let src = "function Looks() { return { foo: 1 }; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert!(comps.is_empty());
    }

    #[test]
    fn detects_react_memo_wrapper() {
        let src = "import {memo} from 'react';\nexport const Card = memo(function C(){ return <div/>; });";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].name, "Card");
        assert_eq!(comps[0].kind, ComponentKind::ReactMemo);
        assert!(comps[0].manual_memo.react_memo);
    }

    #[test]
    fn detects_react_dot_memo_wrapper() {
        let src = "export const X = React.memo(() => <i/>);";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].kind, ComponentKind::ReactMemo);
    }

    #[test]
    fn detects_forward_ref_wrapper() {
        let src = "export const Input = React.forwardRef((p, r) => <input ref={r}/>);";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].kind, ComponentKind::ForwardRef);
    }

    #[test]
    fn file_level_use_no_memo_directive() {
        let src = "\"use no memo\";\nexport function A(){ return <p/>; }";
        let (dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(dir.as_deref(), Some("use no memo"));
        assert_eq!(comps[0].status, Status::OptedOutFile);
    }

    #[test]
    fn component_level_use_no_memo_directive() {
        let src = "export function A(){ return <p/>; }\nexport function B(){ 'use no memo'; return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 2);
        assert_eq!(comps[0].status, Status::Enabled);
        assert_eq!(comps[1].status, Status::OptedOutComponent);
    }

    #[test]
    fn annotation_mode_requires_use_memo_opt_in() {
        let src = "export function In(){ 'use memo'; return <p/>; }\nexport function Out(){ return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Annotation));
        assert_eq!(comps[0].status, Status::OptedInComponent);
        assert_eq!(comps[1].status, Status::DisabledProject);
    }

    #[test]
    fn disabled_project_marks_all_disabled() {
        let src = "export function A(){ return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_disabled());
        assert_eq!(comps[0].status, Status::DisabledProject);
    }

    #[test]
    fn counts_manual_memoization_hooks() {
        let src = "export function A(){\n  const x = useMemo(() => 1, []);\n  const y = useCallback(() => {}, []);\n  const z = useCallback(() => {}, []);\n  return <div/>;\n}";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps[0].manual_memo.use_memo, 1);
        assert_eq!(comps[0].manual_memo.use_callback, 2);
        assert!(!comps[0].manual_memo.react_memo);
    }

    #[test]
    fn line_index_maps_offsets_correctly() {
        let src = "a\nbb\nccc";
        let idx = LineIndex::new(src);
        assert_eq!(idx.offset_to_line_col(0), (1, 1));
        assert_eq!(idx.offset_to_line_col(2), (2, 1));
        assert_eq!(idx.offset_to_line_col(5), (3, 1));
        assert_eq!(idx.offset_to_line_col(7), (3, 3));
    }

    #[test]
    fn supports_fragment_return() {
        let src = "export function F(){ return <><span/></>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
    }

    #[test]
    fn supports_conditional_jsx_return() {
        let src = "export function F({b}: any){ return b ? <a/> : <b/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
    }

    // --- Directive variants ---

    #[test]
    fn use_forget_is_alias_of_use_memo_in_annotation_mode() {
        let src = "export function A(){ 'use forget'; return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Annotation));
        assert_eq!(comps[0].status, Status::OptedInComponent);
    }

    #[test]
    fn use_no_forget_opts_out_file() {
        let src = "\"use no forget\";\nexport function A(){ return <p/>; }";
        let (dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(dir.as_deref(), Some("use no forget"));
        assert_eq!(comps[0].status, Status::OptedOutFile);
    }

    #[test]
    fn gated_use_memo_if_is_recognized() {
        let src = "export function A(){ 'use memo if(flag)'; return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Annotation));
        assert_eq!(comps[0].status, Status::OptedInComponent);
        assert_eq!(comps[0].directive.as_deref(), Some("use memo if(flag)"));
    }

    #[test]
    fn classify_directive_recognizes_all_forms() {
        use super::DirectiveKind::*;
        assert_eq!(classify_directive("use memo"), Some(OptIn));
        assert_eq!(classify_directive("use forget"), Some(OptIn));
        assert_eq!(classify_directive("use no memo"), Some(OptOut));
        assert_eq!(classify_directive("use no forget"), Some(OptOut));
        assert_eq!(classify_directive("use memo if(x)"), Some(GatedOptIn));
        assert_eq!(classify_directive("use memo if(my.flag)"), Some(GatedOptIn));
        assert_eq!(classify_directive("use strict"), None);
        assert_eq!(classify_directive("use memo if"), None);
    }

    // --- Hook detection ---

    #[test]
    fn is_hook_name_matches_use_uppercase_or_digit() {
        use super::heuristics::is_hook_name;
        assert!(is_hook_name("useState"));
        assert!(is_hook_name("use0Indexed"));
        assert!(!is_hook_name("use"));
        assert!(!is_hook_name("useful"));
        assert!(!is_hook_name("User"));
    }

    #[test]
    fn detects_hook_that_calls_other_hook() {
        let src =
            "export function useFetch(url: string){ const [d, set] = useState(null); return d; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].name, "useFetch");
        assert_eq!(comps[0].kind, ComponentKind::Hook);
        assert_eq!(comps[0].status, Status::Enabled);
    }

    #[test]
    fn ignores_use_prefixed_function_that_calls_no_hook() {
        let src = "export function useHelper(x: number){ return x + 1; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert!(comps.is_empty());
    }

    #[test]
    fn detects_hook_arrow_form() {
        let src = "export const useThing = () => { useEffect(() => {}, []); };";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].name, "useThing");
        assert_eq!(comps[0].kind, ComponentKind::Hook);
    }

    // --- Widened component heuristic (calls hook OR returns JSX) ---

    #[test]
    fn component_that_calls_hook_and_returns_null_is_detected() {
        let src = "export function Effecter(){ useEffect(() => {}, []); return null; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Infer));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].name, "Effecter");
        assert_eq!(comps[0].kind, ComponentKind::Function);
    }

    // --- Syntax mode ---

    #[test]
    fn syntax_mode_marks_regular_components_disabled() {
        let src = "export function A(){ return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Syntax));
        assert_eq!(comps[0].status, Status::DisabledProject);
    }

    #[test]
    fn syntax_mode_allows_explicit_opt_in_directive() {
        let src = "export function A(){ 'use memo'; return <p/>; }";
        let (_dir, comps) = analyze_source(src, true, &cfg_enabled(Mode::Syntax));
        assert_eq!(comps[0].status, Status::OptedInComponent);
    }
}
