use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    Parse {
        message: String,
        position: usize,
    },
    Eval(String),
    UnknownFunction {
        name: String,
    },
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
