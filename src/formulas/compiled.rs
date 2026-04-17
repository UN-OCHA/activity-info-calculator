use std::sync::Arc;

use crate::formulas::error::FormulaError;
use crate::formulas::parser::{BinaryOp, Expr, UnaryOp, Value};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CompiledPath {
    pub segments: Arc<[String]>,
    pub originating: bool,
}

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
    Function {
        name: Arc<str>,
        upper_name: Arc<str>,
        args: Arc<[CompiledExpr]>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledExpression {
    pub root: CompiledExpr,
}

pub fn compile_expression(expr: Expr) -> Result<CompiledExpression, FormulaError> {
    Ok(CompiledExpression {
        root: compile_expr(expr)?,
    })
}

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
            let mut compiled_args = Vec::with_capacity(args.len());
            for arg in args {
                compiled_args.push(compile_expr(arg)?);
            }
            let upper_name = name.to_ascii_uppercase();
            Ok(CompiledExpr::Function {
                name: Arc::from(name),
                upper_name: Arc::from(upper_name),
                args: Arc::from(compiled_args),
            })
        }
    }
}
