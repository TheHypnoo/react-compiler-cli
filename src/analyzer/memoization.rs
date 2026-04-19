//! Counts `useMemo` / `useCallback` invocations inside a function body.

use oxc_ast::ast::{Expression, FunctionBody, Statement};

use super::components::argument_as_expression;
use crate::report::ManualMemo;

pub fn scan_body_for_memoization(body: &FunctionBody, manual: &mut ManualMemo) {
    for stmt in &body.statements {
        scan_stmt_for_memoization(stmt, manual);
    }
}

fn scan_stmt_for_memoization(stmt: &Statement, manual: &mut ManualMemo) {
    match stmt {
        Statement::ExpressionStatement(e) => scan_expr_for_memoization(&e.expression, manual),
        Statement::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let Some(init) = &d.init {
                    scan_expr_for_memoization(init, manual);
                }
            }
        }
        Statement::ReturnStatement(r) => {
            if let Some(a) = &r.argument {
                scan_expr_for_memoization(a, manual);
            }
        }
        Statement::BlockStatement(b) => {
            for s in &b.body {
                scan_stmt_for_memoization(s, manual);
            }
        }
        Statement::IfStatement(i) => {
            scan_stmt_for_memoization(&i.consequent, manual);
            if let Some(a) = &i.alternate {
                scan_stmt_for_memoization(a, manual);
            }
        }
        _ => {}
    }
}

fn scan_expr_for_memoization(expr: &Expression, manual: &mut ManualMemo) {
    if let Expression::CallExpression(call) = expr {
        if let Expression::Identifier(id) = &call.callee {
            match id.name.as_str() {
                "useMemo" => manual.use_memo += 1,
                "useCallback" => manual.use_callback += 1,
                _ => {}
            }
        }
        for arg in &call.arguments {
            if let Some(inner) = argument_as_expression(arg) {
                scan_expr_for_memoization(inner, manual);
            }
        }
    }
}
