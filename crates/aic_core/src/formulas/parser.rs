//! Parse formula text into an [`Expr`] AST using the Pest grammar in `expression.pest`.
//!
//! Operator precedence (lowest to highest): `||`, `&&`, comparisons, `+`/`-`, `*`/`/`, unary `!`/`-`,
//! then atoms (literals, `@`originating dotted paths, parenthesized expressions, function calls).

use pest::iterators::Pair;
use pest::Parser as _;
use pest_derive::Parser;

use crate::formulas::error::FormulaError;

/// Generated entrypoint for the Pest grammar in `expression.pest`.
#[derive(Parser)]
#[grammar = "formulas/expression.pest"]
pub struct ExprParser;

/// Runtime value produced by evaluation (`null`, numbers, strings, booleans).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Number(f64),
    String(String),
    Bool(bool),
}

impl Value {
    /// Semantics for `IF`, `&&`/`||`, and comparisons: empty string and null are falsy.
    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(v) => *v,
            Value::Number(v) => *v != 0.0,
            Value::String(v) => !v.is_empty(),
        }
    }
}

/// Unary operators in the AST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

/// Binary operators in the AST (arithmetic, comparison, short-circuit logic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Lte,
    Gte,
    Eq,
    Neq,
    Lt,
    Gt,
    And,
    Or,
}

/// Parsed expression tree before compilation (see [`crate::formulas::compile_expression`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Literal(Value),
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    /// Field path; `originating` is true when the path started with `@` (origin / parent record).
    Variable {
        path: Vec<String>,
        originating: bool,
    },
    Function {
        name: String,
        args: Vec<Expr>,
    },
}

/// Parses a full formula string into an [`Expr`], mapping Pest failures to [`FormulaError::Parse`].
pub fn parse_expression(input: &str) -> Result<Expr, FormulaError> {
    let mut parsed = ExprParser::parse(Rule::full_expr, input).map_err(|error| {
        let position = match error.location {
            pest::error::InputLocation::Pos(p) => p,
            pest::error::InputLocation::Span((p, _)) => p,
        };
        FormulaError::Parse {
            message: error.to_string(),
            position,
        }
    })?;
    let expr_pair = parsed.next().ok_or_else(|| FormulaError::Parse {
        message: "empty expression".to_string(),
        position: 0,
    })?;
    build_expr(expr_pair)
}

/// Dispatches on Pest [`Rule`] to build nested [`Expr`] nodes.
fn build_expr(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    match pair.as_rule() {
        Rule::full_expr => build_expr(single_inner(pair)?),
        Rule::expr => build_expr(single_inner(pair)?),
        Rule::logical_or => fold_binary(pair, build_logical_or_op, build_expr),
        Rule::logical_and => fold_binary(pair, build_logical_and_op, build_expr),
        Rule::comparison => fold_binary(pair, build_comparison_op, build_expr),
        Rule::sum => fold_binary(pair, build_sum_op, build_expr),
        Rule::product => fold_binary(pair, build_product_op, build_expr),
        Rule::unary => build_expr(single_inner(pair)?),
        Rule::atom => build_expr(single_inner(pair)?),
        Rule::number => Ok(Expr::Literal(Value::Number(
            pair.as_str()
                .parse::<f64>()
                .map_err(|e| FormulaError::Parse {
                    message: format!("invalid number '{}': {e}", pair.as_str()),
                    position: pair.as_span().start(),
                })?,
        ))),
        Rule::string => parse_string_literal(pair),
        Rule::boolean => Ok(Expr::Literal(Value::Bool(pair.as_str() == "true"))),
        Rule::dotted_name => parse_dotted_name(pair),
        Rule::function_call => parse_function_call(pair),
        Rule::not_op => parse_not(pair),
        Rule::neg_op => parse_neg(pair),
        _ => Err(FormulaError::Parse {
            message: format!("unsupported grammar rule: {:?}", pair.as_rule()),
            position: pair.as_span().start(),
        }),
    }
}

fn fold_binary<F>(
    pair: Pair<'_, Rule>,
    map_op: impl Fn(Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError>,
    map_expr: F,
) -> Result<Expr, FormulaError>
where
    F: Fn(Pair<'_, Rule>) -> Result<Expr, FormulaError>,
{
    let mut items = pair.into_inner();
    let first = items.next().ok_or_else(|| FormulaError::Parse {
        message: "expected expression".to_string(),
        position: 0,
    })?;
    let mut expr = map_expr(first)?;

    while let Some(op_pair) = items.next() {
        let op = map_op(op_pair)?.ok_or_else(|| FormulaError::Parse {
            message: "expected binary operator".to_string(),
            position: 0,
        })?;
        let rhs_pair = items.next().ok_or_else(|| FormulaError::Parse {
            message: "missing right side operand".to_string(),
            position: 0,
        })?;
        let rhs = map_expr(rhs_pair)?;
        expr = Expr::Binary {
            left: Box::new(expr),
            op,
            right: Box::new(rhs),
        };
    }

    Ok(expr)
}

fn build_logical_or_op(pair: Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError> {
    if pair.as_rule() == Rule::or_op {
        Ok(Some(BinaryOp::Or))
    } else {
        Ok(None)
    }
}

fn build_logical_and_op(pair: Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError> {
    if pair.as_rule() == Rule::and_op {
        Ok(Some(BinaryOp::And))
    } else {
        Ok(None)
    }
}

fn build_sum_op(pair: Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError> {
    if pair.as_rule() != Rule::add_op {
        return Ok(None);
    }
    let op = match pair.as_str() {
        "+" => BinaryOp::Add,
        "-" => BinaryOp::Sub,
        other => {
            return Err(FormulaError::Parse {
                message: format!("invalid add operator: {other}"),
                position: pair.as_span().start(),
            });
        }
    };
    Ok(Some(op))
}

fn build_product_op(pair: Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError> {
    if pair.as_rule() != Rule::mul_op {
        return Ok(None);
    }
    let op = match pair.as_str() {
        "*" => BinaryOp::Mul,
        "/" => BinaryOp::Div,
        other => {
            return Err(FormulaError::Parse {
                message: format!("invalid mul operator: {other}"),
                position: pair.as_span().start(),
            });
        }
    };
    Ok(Some(op))
}

fn build_comparison_op(pair: Pair<'_, Rule>) -> Result<Option<BinaryOp>, FormulaError> {
    if pair.as_rule() != Rule::comp_op {
        return Ok(None);
    }
    let op = match pair.as_str() {
        "==" => BinaryOp::Eq,
        "!=" => BinaryOp::Neq,
        "<" => BinaryOp::Lt,
        ">" => BinaryOp::Gt,
        "<=" => BinaryOp::Lte,
        ">=" => BinaryOp::Gte,
        other => {
            return Err(FormulaError::Parse {
                message: format!("invalid comparison operator: {other}"),
                position: pair.as_span().start(),
            });
        }
    };
    Ok(Some(op))
}

fn parse_string_literal(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    let raw = pair.as_str();
    if raw.len() < 2 {
        return Err(FormulaError::Parse {
            message: "string literal is malformed".to_string(),
            position: pair.as_span().start(),
        });
    }
    let unquoted = &raw[1..raw.len() - 1];
    let mut parsed = String::with_capacity(unquoted.len());
    let mut chars = unquoted.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            parsed.push(ch);
            continue;
        }
        let escaped = chars.next().ok_or_else(|| FormulaError::Parse {
            message: "unterminated escape sequence".to_string(),
            position: pair.as_span().start(),
        })?;
        let translated = match escaped {
            '"' => '"',
            '\\' => '\\',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            other => {
                return Err(FormulaError::Parse {
                    message: format!("unsupported escape sequence: \\{other}"),
                    position: pair.as_span().start(),
                });
            }
        };
        parsed.push(translated);
    }

    Ok(Expr::Literal(Value::String(parsed)))
}

fn parse_dotted_name(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    let mut originating = false;
    let mut path = Vec::new();
    for inner in pair.into_inner() {
        match inner.as_rule() {
            Rule::originating => originating = true,
            Rule::name => path.push(inner.as_str().to_string()),
            _ => {}
        }
    }
    if path.is_empty() {
        return Err(FormulaError::Parse {
            message: "empty field reference".to_string(),
            position: 0,
        });
    }
    Ok(Expr::Variable { path, originating })
}

fn parse_function_call(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    let mut inner = pair.into_inner();
    let name = inner
        .next()
        .map(|n| n.as_str().to_string())
        .ok_or_else(|| FormulaError::Parse {
            message: "function call missing name".to_string(),
            position: 0,
        })?;
    let mut args = Vec::new();
    for arg in inner {
        if arg.as_rule() == Rule::expr {
            args.push(build_expr(arg)?);
        }
    }
    Ok(Expr::Function { name, args })
}

fn parse_not(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    let operand = pair
        .into_inner()
        .next()
        .ok_or_else(|| FormulaError::Parse {
            message: "missing operand for not operator".to_string(),
            position: 0,
        })?;
    Ok(Expr::Unary {
        op: UnaryOp::Not,
        expr: Box::new(build_expr(operand)?),
    })
}

fn parse_neg(pair: Pair<'_, Rule>) -> Result<Expr, FormulaError> {
    let operand = pair
        .into_inner()
        .next()
        .ok_or_else(|| FormulaError::Parse {
            message: "missing operand for negation operator".to_string(),
            position: 0,
        })?;
    Ok(Expr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(build_expr(operand)?),
    })
}

fn single_inner(pair: Pair<'_, Rule>) -> Result<Pair<'_, Rule>, FormulaError> {
    pair.into_inner().next().ok_or_else(|| FormulaError::Parse {
        message: "expected inner expression".to_string(),
        position: 0,
    })
}
