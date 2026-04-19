//! Name heuristics and body signals used to identify React components/hooks.
//!
//! Mirrors `callsHooksOrCreatesJsx` from the React Compiler: a function is a
//! component/hook candidate if it creates JSX somewhere OR calls at least one
//! hook somewhere in its body.

use oxc_ast::ast::{ArrowFunctionExpression, Expression, FunctionBody, Statement};

use super::components::argument_as_expression;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodySignals {
    pub returns_jsx: bool,
    pub calls_hook: bool,
}

pub fn looks_like_component_or_hook(name: &str, signals: BodySignals) -> bool {
    if !signals.returns_jsx && !signals.calls_hook {
        return false;
    }
    is_component_name(name) || is_hook_name(name)
}

pub fn is_component_name(name: &str) -> bool {
    name.chars()
        .next()
        .map(|c| c.is_ascii_uppercase())
        .unwrap_or(false)
}

/// Hook names match /^use[A-Z0-9]/ — e.g. `useState`, `use0Indexed`.
/// `use` alone or `usefoo` are NOT hooks.
pub fn is_hook_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(
        (chars.next(), chars.next(), chars.next(), chars.next()),
        (Some('u'), Some('s'), Some('e'), Some(c))
            if c.is_ascii_uppercase() || c.is_ascii_digit()
    )
}

pub fn arrow_body_signals(arrow: &ArrowFunctionExpression) -> BodySignals {
    if arrow.expression {
        if let Some(Statement::ExpressionStatement(e)) = arrow.body.statements.first() {
            return BodySignals {
                returns_jsx: expression_is_jsx(&e.expression),
                calls_hook: expression_contains_hook_call(&e.expression),
            };
        }
        BodySignals::default()
    } else {
        body_signals(&arrow.body)
    }
}

pub fn body_signals(body: &FunctionBody) -> BodySignals {
    let mut s = BodySignals::default();
    for stmt in &body.statements {
        stmt_signals(stmt, &mut s);
        if s.returns_jsx && s.calls_hook {
            break;
        }
    }
    s
}

fn stmt_signals(stmt: &Statement, s: &mut BodySignals) {
    if !s.returns_jsx && statement_returns_jsx(stmt) {
        s.returns_jsx = true;
    }
    if !s.calls_hook && statement_contains_hook_call(stmt) {
        s.calls_hook = true;
    }
}

fn statement_contains_hook_call(stmt: &Statement) -> bool {
    match stmt {
        Statement::ExpressionStatement(e) => expression_contains_hook_call(&e.expression),
        Statement::VariableDeclaration(v) => v
            .declarations
            .iter()
            .any(|d| d.init.as_ref().is_some_and(expression_contains_hook_call)),
        Statement::ReturnStatement(r) => r
            .argument
            .as_ref()
            .is_some_and(expression_contains_hook_call),
        Statement::BlockStatement(b) => b.body.iter().any(statement_contains_hook_call),
        Statement::IfStatement(i) => {
            statement_contains_hook_call(&i.consequent)
                || i.alternate
                    .as_ref()
                    .is_some_and(statement_contains_hook_call)
        }
        Statement::TryStatement(t) => {
            t.block.body.iter().any(statement_contains_hook_call)
                || t.handler
                    .as_ref()
                    .is_some_and(|h| h.body.body.iter().any(statement_contains_hook_call))
        }
        _ => false,
    }
}

fn expression_contains_hook_call(expr: &Expression) -> bool {
    match expr {
        Expression::CallExpression(call) => {
            if call_is_hook(&call.callee) {
                return true;
            }
            call.arguments
                .iter()
                .any(|arg| argument_as_expression(arg).is_some_and(expression_contains_hook_call))
        }
        Expression::ConditionalExpression(c) => {
            expression_contains_hook_call(&c.test)
                || expression_contains_hook_call(&c.consequent)
                || expression_contains_hook_call(&c.alternate)
        }
        Expression::LogicalExpression(l) => {
            expression_contains_hook_call(&l.left) || expression_contains_hook_call(&l.right)
        }
        Expression::ParenthesizedExpression(p) => expression_contains_hook_call(&p.expression),
        Expression::TSAsExpression(t) => expression_contains_hook_call(&t.expression),
        Expression::TSSatisfiesExpression(t) => expression_contains_hook_call(&t.expression),
        Expression::TSNonNullExpression(t) => expression_contains_hook_call(&t.expression),
        _ => false,
    }
}

fn call_is_hook(callee: &Expression) -> bool {
    match callee {
        Expression::Identifier(id) => is_hook_name(id.name.as_str()),
        Expression::StaticMemberExpression(m) => is_hook_name(m.property.name.as_str()),
        _ => false,
    }
}

fn statement_returns_jsx(stmt: &Statement) -> bool {
    match stmt {
        Statement::ReturnStatement(ret) => {
            if let Some(arg) = &ret.argument {
                expression_is_jsx(arg)
            } else {
                false
            }
        }
        Statement::IfStatement(i) => {
            statement_returns_jsx(&i.consequent)
                || i.alternate
                    .as_ref()
                    .map(statement_returns_jsx)
                    .unwrap_or(false)
        }
        Statement::BlockStatement(b) => b.body.iter().any(statement_returns_jsx),
        Statement::TryStatement(t) => {
            t.block.body.iter().any(statement_returns_jsx)
                || t.handler
                    .as_ref()
                    .map(|h| h.body.body.iter().any(statement_returns_jsx))
                    .unwrap_or(false)
                || t.finalizer
                    .as_ref()
                    .map(|f| f.body.iter().any(statement_returns_jsx))
                    .unwrap_or(false)
        }
        _ => false,
    }
}

fn expression_is_jsx(expr: &Expression) -> bool {
    match expr {
        Expression::JSXElement(_) | Expression::JSXFragment(_) => true,
        Expression::ParenthesizedExpression(p) => expression_is_jsx(&p.expression),
        Expression::ConditionalExpression(c) => {
            expression_is_jsx(&c.consequent) || expression_is_jsx(&c.alternate)
        }
        Expression::LogicalExpression(l) => expression_is_jsx(&l.right),
        Expression::TSAsExpression(t) => expression_is_jsx(&t.expression),
        Expression::TSSatisfiesExpression(t) => expression_is_jsx(&t.expression),
        Expression::TSNonNullExpression(t) => expression_is_jsx(&t.expression),
        _ => false,
    }
}
