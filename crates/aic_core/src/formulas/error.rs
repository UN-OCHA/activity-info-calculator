//! Errors from parsing (`pest`) or evaluating formulas.

use std::fmt::{Display, Formatter};

/// Parse-time or evaluation-time failure for [`crate::formulas::compile_formula`] and friends.
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    /// Invalid syntax or unsupported construct; `position` is a byte offset into the source string.
    Parse {
        message: String,
        position: usize,
    },
    /// Runtime failure (for example division by zero or unsupported aggregate).
    Eval(String),
    /// Function name is not registered in the evaluator.
    UnknownFunction {
        name: String,
    },
    /// Call had fewer or more arguments than allowed for that function.
    FunctionArity {
        name: String,
        expected: &'static str,
        got: usize,
    },
}

impl Display for FormulaError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse { message, position } => {
                write!(f, "parse error at {position}: {message}")
            }
            Self::Eval(message) => write!(f, "evaluation error: {message}"),
            Self::UnknownFunction { name } => write!(f, "unknown function: {name}"),
            Self::FunctionArity {
                name,
                expected,
                got,
            } => write!(
                f,
                "invalid argument count for {name}: expected {expected}, got {got}"
            ),
        }
    }
}

impl std::error::Error for FormulaError {}
