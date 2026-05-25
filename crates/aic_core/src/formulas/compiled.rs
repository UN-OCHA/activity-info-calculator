//! Lowered AST used at evaluation time: shared [`Arc`] slices, uppercased function names, no owned `String` churn in hot paths.

use std::sync::Arc;

use crate::formulas::error::FormulaError;
use crate::formulas::parser::{BinaryOp, Expr, UnaryOp, Value};

/// Dotted path stored as immutable segments plus whether it referred to the originating (`@`) record.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CompiledPath {
    pub segments: Arc<[String]>,
    pub originating: bool,
}

/// Compiled node: mirrors [`Expr`](Expr) but with compact paths and shared function metadata.
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledExpr {
    Literal(Value),
    Binary {
        left: Box<CompiledExpr>,
        op: BinaryOp,
        right: Box<CompiledExpr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<CompiledExpr>,
    },
    Variable(CompiledPath),
    /// `name` preserves casing; `upper_name` is used for dispatch (`IF`, `LOOKUP`, …).
    Function {
        name: Arc<str>,
        upper_name: Arc<str>,
        args: Arc<[CompiledExpr]>,
    },
}

/// Root of a compiled formula, suitable for repeated evaluation with different resolvers.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledExpression {
    pub root: CompiledExpr,
}

/// Walks [`Expr`] and produces a [`CompiledExpression`] (no evaluation).
pub fn compile_expression(expr: Expr) -> Result<CompiledExpression, FormulaError> {
    Ok(CompiledExpression {
        root: compile_expr(expr)?,
    })
}

/// Recursively lowers each [`Expr`] variant into [`CompiledExpr`].
fn compile_expr(expr: Expr) -> Result<CompiledExpr, FormulaError> {
    match expr {
        Expr::Literal(value) => Ok(CompiledExpr::Literal(value)),
        Expr::Binary { left, op, right } => Ok(CompiledExpr::Binary {
            left: Box::new(compile_expr(*left)?),
            op,
            right: Box::new(compile_expr(*right)?),
        }),
        Expr::Unary { op, expr } => Ok(CompiledExpr::Unary {
            op,
            expr: Box::new(compile_expr(*expr)?),
        }),
        Expr::Variable { path, originating } => {
            let segments: Arc<[String]> = path.into();
            Ok(CompiledExpr::Variable(CompiledPath {
                segments,
                originating,
            }))
        }
        Expr::Function { name, args } => {
            let upper_name = name.to_ascii_uppercase();
            let mut compiled_args = Vec::with_capacity(args.len());
            for arg in args {
                compiled_args.push(compile_expr(arg)?);
            }
            if upper_name == "NOT" {
                if compiled_args.len() != 1 {
                    return Err(FormulaError::FunctionArity {
                        name: upper_name,
                        expected: "exact",
                        got: compiled_args.len(),
                    });
                }
                let expr = compiled_args
                    .into_iter()
                    .next()
                    .expect("NOT arity already validated");
                return Ok(CompiledExpr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                });
            }

            if !is_supported_function(upper_name.as_str()) {
                return Err(FormulaError::UnknownFunction { name: upper_name });
            }
            coerce_identifier_args_to_string_literals(upper_name.as_str(), &mut compiled_args);

            Ok(CompiledExpr::Function {
                name: Arc::from(name),
                upper_name: Arc::from(upper_name),
                args: Arc::from(compiled_args),
            })
        }
    }
}

fn is_supported_function(name: &str) -> bool {
    matches!(
        name,
        "IF"
            | "COALESCE"
            | "ISBLANK"
            | "ISNUMBER"
            | "SEARCH"
            | "SUM"
            | "MIN"
            | "MAX"
            | "COUNT"
            | "CONCAT"
            | "LOOKUP"
            | "AGGREGATE"
            | "MOSAIC"
    )
}

fn coerce_identifier_args_to_string_literals(name: &str, args: &mut [CompiledExpr]) {
    let mut indexes = Vec::new();
    match name {
        "LOOKUP" => indexes.push(0),
        "AGGREGATE" => indexes.extend([0, 1]),
        "MOSAIC" => {
            indexes.push(0);
            // Group functions are in slots 4, 6, 8, ... (if present).
            for idx in (4..args.len()).step_by(2) {
                indexes.push(idx);
            }
        }
        _ => {}
    }

    for index in indexes {
        let Some(CompiledExpr::Variable(path)) = args.get_mut(index) else {
            continue;
        };
        if path.originating {
            continue;
        }
        let text = path.segments.join(".");
        args[index] = CompiledExpr::Literal(Value::String(text));
    }
}
