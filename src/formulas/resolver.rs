use serde_json::Value as JsonValue;

use crate::formulas::parser::Value;

pub trait FormulaResolver {
    fn resolve(&self, path: &[String], originating: bool) -> Value;

    fn lookup(&self, _form_id: &str, _criteria: &Value, _expression: &Value) -> Value {
        Value::Null
    }

    fn aggregate(
        &self,
        _function: &str,
        _form_id: &str,
        _criteria: &Value,
        _expression: &Value,
    ) -> Value {
        Value::Null
    }
}

pub struct JsonResolver<'a> {
    current: &'a JsonValue,
    origin: &'a JsonValue,
}

impl<'a> JsonResolver<'a> {
    pub fn new(current: &'a JsonValue, origin: Option<&'a JsonValue>) -> Self {
        Self {
            current,
            origin: origin.unwrap_or(current),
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
        source.get(&dotted).map_or(Value::Null, json_to_value)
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
