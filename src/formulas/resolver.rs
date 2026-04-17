use std::collections::HashMap;

use serde_json::Value as JsonValue;

use crate::formulas::compiled::CompiledExpr;
use crate::formulas::error::FormulaError;
use crate::formulas::evaluator::evaluate_node;
use crate::formulas::parser::Value;

pub trait FormulaResolver {
    fn resolve(&self, path: &[String], originating: bool) -> Value;

    fn lookup(
        &self,
        _form_id: &str,
        _criteria: &CompiledExpr,
        _expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        Ok(Value::Null)
    }

    fn aggregate(
        &self,
        _function: &str,
        _form_id: &str,
        _criteria: &CompiledExpr,
        _expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        Ok(Value::Null)
    }
}

pub struct JsonResolver<'a> {
    current: &'a JsonValue,
    origin: &'a JsonValue,
    foreign_by_form_id: Option<&'a HashMap<String, Vec<JsonValue>>>,
}

impl<'a> JsonResolver<'a> {
    pub fn new(current: &'a JsonValue, origin: Option<&'a JsonValue>) -> Self {
        Self::new_with_foreign(current, origin, None)
    }

    pub fn new_with_foreign(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a HashMap<String, Vec<JsonValue>>>,
    ) -> Self {
        Self {
            current,
            origin: origin.unwrap_or(current),
            foreign_by_form_id,
        }
    }
}

impl FormulaResolver for JsonResolver<'_> {
    fn resolve(&self, path: &[String], originating: bool) -> Value {
        let source = if originating {
            self.origin
        } else {
            self.current
        };
        let dotted = path.join(".");
        if let Some(value) = source.get(&dotted) {
            return json_to_value(value);
        }

        let mut cursor = source;
        for segment in path {
            match cursor {
                JsonValue::Object(map) => {
                    if let Some(next) = map.get(segment) {
                        cursor = next;
                    } else {
                        return Value::Null;
                    }
                }
                _ => return Value::Null,
            }
        }
        json_to_value(cursor)
    }

    fn lookup(
        &self,
        form_id: &str,
        criteria: &CompiledExpr,
        expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        let records = match self.foreign_by_form_id.and_then(|all| all.get(form_id)) {
            Some(records) => records,
            None => {
                tracing::debug!("lookup: no foreign records found for form_id={}", form_id);
                return Ok(Value::Null);
            }
        };

        for record in records {
            let scoped =
                JsonResolver::new_with_foreign(record, Some(self.origin), self.foreign_by_form_id);
            let criteria_value = evaluate_node(criteria, &scoped)?;
            if !criteria_value.is_truthy() {
                continue;
            }
            let expression_value = evaluate_node(expression, &scoped)?;
            return Ok(expression_value);
        }

        tracing::debug!("lookup: no match for form_id={}", form_id);
        Ok(Value::Null)
    }

    fn aggregate(
        &self,
        function: &str,
        form_id: &str,
        criteria: &CompiledExpr,
        expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        let records = match self.foreign_by_form_id.and_then(|all| all.get(form_id)) {
            Some(records) => records,
            None => {
                tracing::debug!(
                    "aggregate: no foreign records found for form_id={}, function={}",
                    form_id,
                    function
                );
                return Ok(Value::Null);
            }
        };

        let function = function.to_ascii_uppercase();
        let mut values = Vec::new();
        for record in records {
            let scoped =
                JsonResolver::new_with_foreign(record, Some(self.origin), self.foreign_by_form_id);
            let criteria_value = evaluate_node(criteria, &scoped)?;
            if criteria_value.is_truthy() {
                let expression_value = evaluate_node(expression, &scoped)?;
                values.push(expression_value);
            }
        }

        if values.is_empty() {
            tracing::debug!(
                "aggregate: no matching records function={}, form_id={}",
                function,
                form_id
            );
            return Ok(Value::Null);
        }

        let result = match function.as_str() {
            "SUM" => Value::Number(values.iter().map(number).sum()),
            "COUNT" => Value::Number(values.len() as f64),
            "MIN" => {
                let min = values.iter().map(number).fold(f64::INFINITY, f64::min);
                Value::Number(min)
            }
            "MAX" => {
                let max = values.iter().map(number).fold(f64::NEG_INFINITY, f64::max);
                Value::Number(max)
            }
            "AVG" => {
                let sum: f64 = values.iter().map(number).sum();
                Value::Number(sum / values.len() as f64)
            }
            _ => {
                return Err(FormulaError::Eval(format!(
                    "unsupported aggregate function '{}'",
                    function
                )));
            }
        };
        Ok(result)
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Number(v) => *v,
        Value::Bool(v) => {
            if *v {
                1.0
            } else {
                0.0
            }
        }
        Value::String(v) => v.parse::<f64>().unwrap_or(0.0),
        Value::Null => 0.0,
    }
}

pub fn json_to_value(value: &JsonValue) -> Value {
    match value {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(v) => Value::Bool(*v),
        JsonValue::Number(v) => Value::Number(v.as_f64().unwrap_or(0.0)),
        JsonValue::String(v) => Value::String(v.clone()),
        JsonValue::Array(_) | JsonValue::Object(_) => Value::Null,
    }
}

pub fn value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::Null => JsonValue::Null,
        Value::Bool(v) => JsonValue::Bool(*v),
        Value::Number(v) => JsonValue::from(*v),
        Value::String(v) => JsonValue::String(v.clone()),
    }
}
