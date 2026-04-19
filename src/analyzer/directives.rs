//! Directives recognized by babel-plugin-react-compiler.
//! Matches `tryFindDirectiveEnablingMemoization` / `findDirectiveDisablingMemoization`
//! in src/Entrypoint/Program.ts (Facebook/react).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveKind {
    OptIn,      // "use memo" | "use forget"
    OptOut,     // "use no memo" | "use no forget"
    GatedOptIn, // "use memo if(<ident>)"
}

pub fn classify_directive(value: &str) -> Option<DirectiveKind> {
    match value {
        "use memo" | "use forget" => Some(DirectiveKind::OptIn),
        "use no memo" | "use no forget" => Some(DirectiveKind::OptOut),
        v if v.starts_with("use memo if(") && v.ends_with(')') => Some(DirectiveKind::GatedOptIn),
        _ => None,
    }
}

pub fn read_directive(directives: &[oxc_ast::ast::Directive]) -> Option<String> {
    for d in directives {
        let value = d.expression.value.as_str();
        if classify_directive(value).is_some() {
            return Some(value.to_string());
        }
    }
    None
}
