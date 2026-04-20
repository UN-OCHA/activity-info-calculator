//! [`FormulaResolver`] bridges compiled formulas to your data model; [`JsonResolver`] implements it
//! for `serde_json::Value` rows (current record, optional origin, foreign forms, memos).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value as JsonValue;

use crate::formulas::compiled::CompiledExpr;
use crate::formulas::error::FormulaError;
use crate::formulas::evaluator::evaluate_node;
use crate::formulas::parser::Value;

/// Supplies field values and cross-form semantics while a formula is evaluated.
pub trait FormulaResolver {
    /// Reads a dotted path from the current record or, when `originating`, from the origin record.
    fn resolve(&self, path: &[String], originating: bool) -> Value;

    /// First foreign record matching `criteria` evaluated in that record’s scope; default returns null.
    fn lookup(
        &self,
        _form_id: &str,
        _criteria: &CompiledExpr,
        _expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        Ok(Value::Null)
    }

    /// Reduces matching foreign rows with `function` (`SUM`, `COUNT`, `MIN`, `MAX`, `AVG`); default returns null.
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

/// [`FormulaResolver`] backed by JSON objects for the “current” form row and optional related data.
pub struct JsonResolver<'a> {
    current: &'a JsonValue,
    origin: &'a JsonValue,
    foreign_by_form_id: Option<&'a HashMap<String, Arc<Vec<JsonValue>>>>,
    form_ref_to_id: Option<&'a HashMap<String, String>>,
    lookup_memo: Option<&'a RefCell<HashMap<String, Value>>>,
    aggregate_memo: Option<&'a RefCell<HashMap<String, Value>>>,
}

impl<'a> JsonResolver<'a> {
    /// Current record only; `origin` defaults to `current` when resolving `@` paths.
    pub fn new(current: &'a JsonValue, origin: Option<&'a JsonValue>) -> Self {
        Self::new_with_foreign(current, origin, None)
    }

    /// Adds optional preloaded foreign form rows keyed by **form id** (see also [`Self::new_with_context`] for label→id mapping).
    pub fn new_with_foreign(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a HashMap<String, Arc<Vec<JsonValue>>>>,
    ) -> Self {
        Self::new_with_context(current, origin, foreign_by_form_id, None)
    }

    /// Foreign rows plus `form_ref_to_id` so `LOOKUP("SomeLabel", …)` can resolve to a concrete id.
    pub fn new_with_context(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a HashMap<String, Arc<Vec<JsonValue>>>>,
        form_ref_to_id: Option<&'a HashMap<String, String>>,
    ) -> Self {
        Self::new_with_context_and_memo(
            current,
            origin,
            foreign_by_form_id,
            form_ref_to_id,
            None,
            None,
        )
    }

    /// Full constructor used by the external-calculation runner: optional memos deduplicate nested lookups/aggregates.
    pub fn new_with_context_and_memo(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a HashMap<String, Arc<Vec<JsonValue>>>>,
        form_ref_to_id: Option<&'a HashMap<String, String>>,
        lookup_memo: Option<&'a RefCell<HashMap<String, Value>>>,
        aggregate_memo: Option<&'a RefCell<HashMap<String, Value>>>,
    ) -> Self {
        Self {
            current,
            origin: origin.unwrap_or(current),
            foreign_by_form_id,
            form_ref_to_id,
            lookup_memo,
            aggregate_memo,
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
        let resolved_form_id = self
            .form_ref_to_id
            .and_then(|map| map.get(form_id))
            .map(String::as_str)
            .unwrap_or(form_id);
        let records = match self
            .foreign_by_form_id
            .and_then(|all| all.get(resolved_form_id))
        {
            Some(records) => records,
            None => {
                tracing::debug!(
                    "lookup: no foreign records found for form_ref={}, resolved_form_id={}",
                    form_id,
                    resolved_form_id
                );
                return Ok(Value::Null);
            }
        };

        let memo_key = lookup_memo_key(resolved_form_id, criteria, expression);
        if let (Some(key), Some(memo)) = (&memo_key, self.lookup_memo) {
            if let Some(hit) = memo.borrow().get(key) {
                return Ok(hit.clone());
            }
        }

        let criteria_is_blank = is_blank_criteria_expr(criteria);
        for record in records.iter() {
            let scoped = JsonResolver::new_with_context_and_memo(
                record,
                Some(self.origin),
                self.foreign_by_form_id,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }
            let expression_value = evaluate_node(expression, &scoped)?;
            if let (Some(key), Some(memo)) = (&memo_key, self.lookup_memo) {
                memo.borrow_mut()
                    .insert(key.clone(), expression_value.clone());
            }
            return Ok(expression_value);
        }

        tracing::debug!("lookup: no match for form_id={}", form_id);
        if let (Some(key), Some(memo)) = (&memo_key, self.lookup_memo) {
            memo.borrow_mut().insert(key.clone(), Value::Null);
        }
        Ok(Value::Null)
    }

    fn aggregate(
        &self,
        function: &str,
        form_id: &str,
        criteria: &CompiledExpr,
        expression: &CompiledExpr,
    ) -> Result<Value, FormulaError> {
        let resolved_form_id = self
            .form_ref_to_id
            .and_then(|map| map.get(form_id))
            .map(String::as_str)
            .unwrap_or(form_id);
        let records = match self
            .foreign_by_form_id
            .and_then(|all| all.get(resolved_form_id))
        {
            Some(records) => records,
            None => {
                tracing::debug!(
                    "aggregate: no foreign records found for form_ref={}, resolved_form_id={}, function={}",
                    form_id,
                    resolved_form_id,
                    function
                );
                return Ok(Value::Null);
            }
        };

        let function = function.to_ascii_uppercase();
        let memo_key = aggregate_memo_key(&function, resolved_form_id, criteria, expression);
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            if let Some(hit) = memo.borrow().get(key) {
                return Ok(hit.clone());
            }
        }
        let criteria_is_blank = is_blank_criteria_expr(criteria);
        let mut values = Vec::new();
        for record in records.iter() {
            let scoped = JsonResolver::new_with_context_and_memo(
                record,
                Some(self.origin),
                self.foreign_by_form_id,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }
            let expression_value = evaluate_node(expression, &scoped)?;
            values.push(expression_value);
        }

        if values.is_empty() {
            tracing::debug!(
                "aggregate: no matching records function={}, form_id={}",
                function,
                form_id
            );
            if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
                memo.borrow_mut().insert(key.clone(), Value::Null);
            }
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
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            memo.borrow_mut().insert(key.clone(), result.clone());
        }
        Ok(result)
    }
}

/// Treats literal null or blank string criteria as “match all” for lookup/aggregate scans.
fn is_blank_criteria_expr(criteria: &CompiledExpr) -> bool {
    match criteria {
        CompiledExpr::Literal(Value::Null) => true,
        CompiledExpr::Literal(Value::String(v)) => v.trim().is_empty(),
        _ => false,
    }
}

/// Numeric coercion for aggregate helpers (same rules as the evaluator’s number coercion).
pub fn number(value: &Value) -> f64 {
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

/// Cache key for `LOOKUP` when criteria/expression do not reference `@` (otherwise uncacheable).
fn lookup_memo_key(
    resolved_form_id: &str,
    criteria: &CompiledExpr,
    expression: &CompiledExpr,
) -> Option<String> {
    if contains_originating_ref(criteria) || contains_originating_ref(expression) {
        return None;
    }
    Some(format!(
        "lookup|{}|{:?}|{:?}",
        resolved_form_id, criteria, expression
    ))
}

/// Cache key for `AGGREGATE` when criteria/expression do not reference `@`.
fn aggregate_memo_key(
    function: &str,
    resolved_form_id: &str,
    criteria: &CompiledExpr,
    expression: &CompiledExpr,
) -> Option<String> {
    if contains_originating_ref(criteria) || contains_originating_ref(expression) {
        return None;
    }
    Some(format!(
        "aggregate|{}|{}|{:?}|{:?}",
        function, resolved_form_id, criteria, expression
    ))
}

/// True if any variable in the subtree uses originating (`@`) resolution.
fn contains_originating_ref(expr: &CompiledExpr) -> bool {
    match expr {
        CompiledExpr::Literal(_) => false,
        CompiledExpr::Variable(path) => path.originating,
        CompiledExpr::Unary { expr, .. } => contains_originating_ref(expr),
        CompiledExpr::Binary { left, right, .. } => {
            contains_originating_ref(left) || contains_originating_ref(right)
        }
        CompiledExpr::Function { args, .. } => args.iter().any(contains_originating_ref),
    }
}

/// Converts JSON scalars to [`Value`]; arrays and objects map to null (not used as formula scalars here).
pub fn json_to_value(value: &JsonValue) -> Value {
    match value {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(v) => Value::Bool(*v),
        JsonValue::Number(v) => Value::Number(v.as_f64().unwrap_or(0.0)),
        JsonValue::String(v) => Value::String(v.clone()),
        JsonValue::Array(_) | JsonValue::Object(_) => Value::Null,
    }
}

/// Converts a formula [`Value`] back to JSON for record updates.
pub fn value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::Null => JsonValue::Null,
        Value::Bool(v) => JsonValue::Bool(*v),
        Value::Number(v) => JsonValue::from(*v),
        Value::String(v) => JsonValue::String(v.clone()),
    }
}
