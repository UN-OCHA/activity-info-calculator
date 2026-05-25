//! Evaluate [`CompiledExpression`](CompiledExpression) trees against a [`FormulaResolver`].
//!
//! Implements built-ins (`IF`, `COALESCE`, `LOOKUP`, `AGGREGATE`, …), short-circuit `&&`/`||`, and
//! dispatches aggregate/lookup details to the resolver.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::formulas::compiled::{CompiledExpr, CompiledExpression};
use crate::formulas::error::FormulaError;
use crate::formulas::parser::{BinaryOp, UnaryOp, Value};
use crate::formulas::resolver::{non_blank_number, number, FormulaResolver};

/// Min/max inclusive argument count for a built-in function name (uppercase key in the map).
#[derive(Debug, Clone, Copy)]
struct FunctionSpec {
    min_args: usize,
    max_args: usize,
}

static FUNCTION_SPECS: OnceLock<HashMap<&'static str, FunctionSpec>> = OnceLock::new();

/// Evaluates the full compiled expression tree starting at `compiled.root`.
pub fn evaluate_compiled(
    compiled: &CompiledExpression,
    resolver: &dyn FormulaResolver,
) -> Result<Value, FormulaError> {
    evaluate_node(&compiled.root, resolver)
}

/// Evaluates a single [`CompiledExpr`] node; shared with [`JsonResolver`](crate::formulas::JsonResolver) for nested lookups.
pub(crate) fn evaluate_node(
    node: &CompiledExpr,
    resolver: &dyn FormulaResolver,
) -> Result<Value, FormulaError> {
    match node {
        CompiledExpr::Literal(value) => Ok(value.clone()),
        CompiledExpr::Variable(path) => {
            Ok(resolver.resolve(path.segments.as_ref(), path.originating))
        }
        CompiledExpr::Unary { op, expr } => eval_unary(*op, expr, resolver),
        CompiledExpr::Binary { left, op, right } => eval_binary(left, *op, right, resolver),
        CompiledExpr::Function {
            upper_name, args, ..
        } => eval_function(upper_name, args, resolver),
    }
}

/// Unary `!` and numeric negation.
fn eval_unary(
    op: UnaryOp,
    expr: &CompiledExpr,
    resolver: &dyn FormulaResolver,
) -> Result<Value, FormulaError> {
    let value = evaluate_node(expr, resolver)?;
    match op {
        UnaryOp::Not => Ok(Value::Bool(!truthy(&value))),
        UnaryOp::Neg => Ok(Value::Number(-number(&value))),
    }
}

/// Binary operators; `&&` / `||` short-circuit before evaluating the right side when possible.
fn eval_binary(
    left: &CompiledExpr,
    op: BinaryOp,
    right: &CompiledExpr,
    resolver: &dyn FormulaResolver,
) -> Result<Value, FormulaError> {
    let left_value = evaluate_node(left, resolver)?;

    match op {
        BinaryOp::And => {
            if !truthy(&left_value) {
                return Ok(Value::Bool(false));
            }
            let right_value = evaluate_node(right, resolver)?;
            return Ok(Value::Bool(truthy(&right_value)));
        }
        BinaryOp::Or => {
            if truthy(&left_value) {
                return Ok(Value::Bool(true));
            }
            let right_value = evaluate_node(right, resolver)?;
            return Ok(Value::Bool(truthy(&right_value)));
        }
        _ => {}
    }

    let right_value = evaluate_node(right, resolver)?;
    match op {
        BinaryOp::Add => Ok(Value::Number(number(&left_value) + number(&right_value))),
        BinaryOp::Sub => Ok(Value::Number(number(&left_value) - number(&right_value))),
        BinaryOp::Mul => Ok(Value::Number(number(&left_value) * number(&right_value))),
        BinaryOp::Div => {
            let rhs = number(&right_value);
            if rhs == 0.0 {
                return Err(FormulaError::Eval("division by zero".to_string()));
            }
            Ok(Value::Number(number(&left_value) / rhs))
        }
        BinaryOp::Eq => Ok(Value::Bool(equal(&left_value, &right_value))),
        BinaryOp::Neq => Ok(Value::Bool(!equal(&left_value, &right_value))),
        BinaryOp::Lt => Ok(Value::Bool(number(&left_value) < number(&right_value))),
        BinaryOp::Gt => Ok(Value::Bool(number(&left_value) > number(&right_value))),
        BinaryOp::Lte => Ok(Value::Bool(number(&left_value) <= number(&right_value))),
        BinaryOp::Gte => Ok(Value::Bool(number(&left_value) >= number(&right_value))),
        BinaryOp::And | BinaryOp::Or => unreachable!(),
    }
}

/// Dispatches by uppercased function name after arity checks against the static function table.
fn eval_function(
    upper_name: &str,
    args: &[CompiledExpr],
    resolver: &dyn FormulaResolver,
) -> Result<Value, FormulaError> {
    let specs = function_specs();
    if let Some(spec) = specs.get(upper_name) {
        if args.len() < spec.min_args || args.len() > spec.max_args {
            return Err(FormulaError::FunctionArity {
                name: upper_name.to_string(),
                expected: expected_arity(spec),
                got: args.len(),
            });
        }
    } else {
        return Err(FormulaError::UnknownFunction {
            name: upper_name.to_string(),
        });
    }

    match upper_name {
        "IF" => {
            let condition = evaluate_node(&args[0], resolver)?;
            if truthy(&condition) {
                evaluate_node(&args[1], resolver)
            } else if args.len() == 3 {
                evaluate_node(&args[2], resolver)
            } else {
                Ok(Value::Null)
            }
        }
        "COALESCE" => {
            for arg in args {
                let value = evaluate_node(arg, resolver)?;
                if !matches!(value, Value::Null)
                    && !matches!(value, Value::String(ref s) if s.is_empty())
                {
                    return Ok(value);
                }
            }
            Ok(Value::Null)
        }
        "ISBLANK" => {
            let value = evaluate_node(&args[0], resolver)?;
            Ok(Value::Bool(
                matches!(value, Value::Null)
                    || matches!(value, Value::String(ref s) if s.is_empty()),
            ))
        }
        "ISNUMBER" => Ok(Value::Bool(matches!(
            evaluate_node(&args[0], resolver)?,
            Value::Number(_)
        ))),
        "SEARCH" => {
            let needle = as_string(&evaluate_node(&args[0], resolver)?);
            let haystack = as_string(&evaluate_node(&args[1], resolver)?);
            let start_index = if args.len() == 3 {
                number(&evaluate_node(&args[2], resolver)?)
            } else {
                1.0
            };
            Ok(search_in_text(&needle, &haystack, start_index))
        }
        "SUM" => {
            let mut total = 0.0;
            for arg in args {
                total += number(&evaluate_node(arg, resolver)?);
            }
            Ok(Value::Number(total))
        }
        "MIN" | "MAX" => {
            let mut best: Option<f64> = None;
            for arg in args {
                let value = evaluate_node(arg, resolver)?;
                let Some(v) = non_blank_number(&value) else {
                    continue;
                };
                best = Some(match (upper_name, best) {
                    ("MIN", Some(current)) => current.min(v),
                    ("MAX", Some(current)) => current.max(v),
                    _ => v,
                });
            }
            Ok(best.map(Value::Number).unwrap_or(Value::Null))
        }
        "COUNT" => {
            let mut count = 0;
            for arg in args {
                let value = evaluate_node(arg, resolver)?;
                if !matches!(value, Value::Null)
                    && !matches!(value, Value::String(ref s) if s.is_empty())
                {
                    count += 1;
                }
            }
            Ok(Value::Number(count as f64))
        }
        "CONCAT" => {
            let mut out = String::new();
            for arg in args {
                out.push_str(&as_string(&evaluate_node(arg, resolver)?));
            }
            Ok(Value::String(out))
        }
        "LOOKUP" => {
            let form_id = as_string(&evaluate_node(&args[0], resolver)?);
            resolver.lookup(&form_id, &args[1], &args[2])
        }
        "AGGREGATE" => {
            let function = as_string(&evaluate_node(&args[0], resolver)?);
            let form_id = as_string(&evaluate_node(&args[1], resolver)?);
            resolver.aggregate(&function, &form_id, &args[2], &args[3])
        }
        "MOSAIC" => {
            if args.len() < 5 || args.len() % 2 == 0 {
                return Err(FormulaError::Eval(
                    "MOSAIC expects 5+ args: table, filter, value, and GroupCol/GroupFn pairs"
                        .to_string(),
                ));
            }
            let form_id = as_string(&evaluate_node(&args[0], resolver)?);
            let mut group_cols = Vec::new();
            let mut group_fns = Vec::new();
            for idx in (3..args.len()).step_by(2) {
                group_cols.push(args[idx].clone());
                group_fns.push(as_string(&evaluate_node(&args[idx + 1], resolver)?));
            }
            resolver.mosaic(&form_id, &args[1], &args[2], &group_cols, &group_fns)
        }
        _ => Err(FormulaError::UnknownFunction {
            name: upper_name.to_string(),
        }),
    }
}

/// Lazily-built table of supported functions and allowed argument counts.
fn function_specs() -> &'static HashMap<&'static str, FunctionSpec> {
    FUNCTION_SPECS.get_or_init(|| {
        HashMap::from([
            (
                "IF",
                FunctionSpec {
                    min_args: 2,
                    max_args: 3,
                },
            ),
            (
                "COALESCE",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "ISBLANK",
                FunctionSpec {
                    min_args: 1,
                    max_args: 1,
                },
            ),
            (
                "ISNUMBER",
                FunctionSpec {
                    min_args: 1,
                    max_args: 1,
                },
            ),
            (
                "SEARCH",
                FunctionSpec {
                    min_args: 2,
                    max_args: 3,
                },
            ),
            (
                "SUM",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "MIN",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "MAX",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "COUNT",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "CONCAT",
                FunctionSpec {
                    min_args: 1,
                    max_args: usize::MAX,
                },
            ),
            (
                "LOOKUP",
                FunctionSpec {
                    min_args: 3,
                    max_args: 3,
                },
            ),
            (
                "AGGREGATE",
                FunctionSpec {
                    min_args: 4,
                    max_args: 4,
                },
            ),
            (
                "MOSAIC",
                FunctionSpec {
                    min_args: 5,
                    max_args: usize::MAX,
                },
            ),
        ])
    })
}

fn expected_arity(spec: &FunctionSpec) -> &'static str {
    if spec.min_args == spec.max_args {
        "exact"
    } else {
        "range"
    }
}
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(v) => *v != 0.0,
        Value::String(v) => !v.is_empty(),
    }
}

fn as_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::String(v) => v.clone(),
    }
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        _ => as_string(left) == as_string(right),
    }
}

fn search_in_text(substring: &str, string: &str, start_index: f64) -> Value {
    let total_chars = string.chars().count();
    let start = if start_index.is_finite() {
        start_index.floor().max(1.0) as usize
    } else {
        1
    };
    if start > total_chars + 1 {
        return Value::Null;
    }

    let start_byte = if start <= 1 {
        0
    } else {
        string
            .char_indices()
            .nth(start - 1)
            .map_or(string.len(), |(idx, _)| idx)
    };
    let haystack_slice = &string[start_byte..];
    if substring.is_empty() {
        return Value::Number(start as f64);
    }

    let needle_lower = substring.to_lowercase();
    let haystack_lower = haystack_slice.to_lowercase();
    let Some(found_byte) = haystack_lower.find(&needle_lower) else {
        return Value::Null;
    };

    let offset_chars = haystack_lower[..found_byte].chars().count();
    Value::Number((start + offset_chars) as f64)
}
