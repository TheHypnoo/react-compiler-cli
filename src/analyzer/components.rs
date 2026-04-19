//! Collects React components and hooks from a parsed `Program`.

use oxc_ast::ast::{
    ArrowFunctionExpression, BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression,
    Function, Program, Statement, VariableDeclarator,
};

use super::directives::read_directive;
use super::heuristics::{
    arrow_body_signals, body_signals, is_hook_name, looks_like_component_or_hook,
};
use super::location::{span_to_location, LineIndex};
use super::memoization::scan_body_for_memoization;
use crate::report::{ComponentKind, ComponentReport, ManualMemo, Status};

pub fn collect_program_components(
    program: &Program,
    out: &mut Vec<ComponentReport>,
    line_index: &LineIndex,
) {
    for stmt in &program.body {
        collect_statement_components(stmt, out, line_index);
    }
}

fn collect_statement_components(
    stmt: &Statement,
    out: &mut Vec<ComponentReport>,
    line_index: &LineIndex,
) {
    match stmt {
        Statement::FunctionDeclaration(f) => {
            if let Some(c) = component_from_function(f, None, line_index) {
                out.push(c);
            }
        }
        Statement::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let Some(c) = component_from_declarator(d, line_index) {
                    out.push(c);
                }
            }
        }
        Statement::ExportNamedDeclaration(e) => {
            if let Some(decl) = &e.declaration {
                collect_declaration_components(decl, out, line_index);
            }
        }
        Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                if let Some(c) = component_from_function(f, None, line_index) {
                    out.push(c);
                }
            }
            _ => {
                if let Some(expr) = default_decl_as_expression(&e.declaration) {
                    if let Some(c) = component_from_expression(expr, None, line_index) {
                        out.push(c);
                    }
                }
            }
        },
        _ => {}
    }
}

fn default_decl_as_expression<'a, 'b>(
    decl: &'b ExportDefaultDeclarationKind<'a>,
) -> Option<&'b Expression<'a>> {
    use ExportDefaultDeclarationKind::*;
    match decl {
        FunctionDeclaration(_) | ClassDeclaration(_) => None,
        // The `Expression` variants are inherited into
        // `ExportDefaultDeclarationKind` with the same discriminants.
        _ => match decl {
            ArrowFunctionExpression(e) => {
                Some(unsafe { &*(e as *const _ as *const Expression<'a>) })
            }
            _ => None,
        },
    }
}

fn collect_declaration_components(
    decl: &Declaration,
    out: &mut Vec<ComponentReport>,
    line_index: &LineIndex,
) {
    match decl {
        Declaration::FunctionDeclaration(f) => {
            if let Some(c) = component_from_function(f, None, line_index) {
                out.push(c);
            }
        }
        Declaration::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let Some(c) = component_from_declarator(d, line_index) {
                    out.push(c);
                }
            }
        }
        _ => {}
    }
}

fn component_from_declarator(
    d: &VariableDeclarator,
    line_index: &LineIndex,
) -> Option<ComponentReport> {
    let BindingPattern::BindingIdentifier(id) = &d.id else {
        return None;
    };
    let name = id.name.as_str().to_string();
    if !super::heuristics::is_component_name(&name) && !is_hook_name(&name) {
        return None;
    }
    let init = d.init.as_ref()?;
    component_from_expression(init, Some(name), line_index)
}

fn component_from_expression(
    expr: &Expression,
    name_hint: Option<String>,
    line_index: &LineIndex,
) -> Option<ComponentReport> {
    match expr {
        Expression::ArrowFunctionExpression(arrow) => {
            let name = name_hint.as_deref().unwrap_or("");
            if looks_like_component_or_hook(name, arrow_body_signals(arrow)) {
                let kind = if is_hook_name(name) {
                    ComponentKind::Hook
                } else {
                    ComponentKind::Arrow
                };
                Some(build_component_from_arrow(
                    arrow, name_hint, kind, line_index,
                ))
            } else {
                None
            }
        }
        Expression::FunctionExpression(func) => {
            component_from_function(func, name_hint, line_index)
        }
        Expression::CallExpression(call) => {
            let wrapper = wrapper_kind(&call.callee)?;
            for arg in &call.arguments {
                if let Some(expr) = argument_as_expression(arg) {
                    let mut inner = component_from_expression(expr, name_hint.clone(), line_index)?;
                    inner.kind = wrapper;
                    if matches!(wrapper, ComponentKind::ReactMemo) {
                        inner.manual_memo.react_memo = true;
                    }
                    return Some(inner);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn argument_as_expression<'a, 'b>(
    arg: &'b oxc_ast::ast::Argument<'a>,
) -> Option<&'b Expression<'a>> {
    use oxc_ast::ast::Argument::*;
    match arg {
        SpreadElement(_) => None,
        // Every other variant is inherited from Expression — we can treat
        // &Argument as &Expression because of the repr-compatible inheritance
        // used by oxc's `inherit_variants` macro.
        other => Some(unsafe { &*(other as *const _ as *const Expression<'a>) }),
    }
}

fn wrapper_kind(callee: &Expression) -> Option<ComponentKind> {
    match callee {
        Expression::Identifier(id) => match id.name.as_str() {
            "memo" => Some(ComponentKind::ReactMemo),
            "forwardRef" => Some(ComponentKind::ForwardRef),
            _ => None,
        },
        Expression::StaticMemberExpression(m) => {
            if let Expression::Identifier(obj) = &m.object {
                if obj.name.as_str() == "React" {
                    match m.property.name.as_str() {
                        "memo" => return Some(ComponentKind::ReactMemo),
                        "forwardRef" => return Some(ComponentKind::ForwardRef),
                        _ => {}
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn component_from_function(
    func: &Function,
    name_hint: Option<String>,
    line_index: &LineIndex,
) -> Option<ComponentReport> {
    let name = name_hint
        .or_else(|| func.id.as_ref().map(|id| id.name.as_str().to_string()))
        .unwrap_or_else(|| "<anonymous>".to_string());
    let body = func.body.as_ref()?;
    let signals = body_signals(body);
    if !looks_like_component_or_hook(&name, signals) {
        return None;
    }
    let kind = if is_hook_name(&name) {
        ComponentKind::Hook
    } else {
        ComponentKind::Function
    };
    let directive = read_directive(&body.directives);
    let mut manual = ManualMemo::default();
    scan_body_for_memoization(body, &mut manual);
    Some(ComponentReport {
        name,
        kind,
        loc: span_to_location(func.span, line_index),
        status: Status::Enabled, // filled in by classify()
        directive,
        manual_memo: manual,
        deep: None,
    })
}

fn build_component_from_arrow(
    arrow: &ArrowFunctionExpression,
    name_hint: Option<String>,
    kind: ComponentKind,
    line_index: &LineIndex,
) -> ComponentReport {
    let name = name_hint.unwrap_or_else(|| "<anonymous>".to_string());
    let directive = read_directive(&arrow.body.directives);
    let mut manual = ManualMemo::default();
    scan_body_for_memoization(&arrow.body, &mut manual);
    ComponentReport {
        name,
        kind,
        loc: span_to_location(arrow.span, line_index),
        status: Status::Enabled,
        directive,
        manual_memo: manual,
        deep: None,
    }
}
