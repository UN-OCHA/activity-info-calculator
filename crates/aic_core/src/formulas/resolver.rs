//! [`FormulaResolver`] bridges compiled formulas to your data model; [`JsonResolver`] implements it
//! for `serde_json::Value` rows (current record, optional origin, foreign forms, memos).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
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
    aggregate_prefilter_index_memo:
        Option<&'a RefCell<HashMap<String, HashMap<String, Vec<usize>>>>>,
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
        aggregate_prefilter_index_memo: Option<
            &'a RefCell<HashMap<String, HashMap<String, Vec<usize>>>>,
        >,
    ) -> Self {
        Self {
            current,
            origin: origin.unwrap_or(current),
            foreign_by_form_id,
            form_ref_to_id,
            lookup_memo,
            aggregate_memo,
            aggregate_prefilter_index_memo,
        }
    }
}

impl JsonResolver<'_> {
    fn prefilter_candidate_indices(
        &self,
        resolved_form_id: &str,
        records: &Arc<Vec<JsonValue>>,
        conditions: &[PrefilterCondition],
    ) -> Option<Vec<usize>> {
        if conditions.is_empty() {
            return None;
        }
        let index_memo = self.aggregate_prefilter_index_memo?;
        let prefilter_signature = conditions
            .iter()
            .map(PrefilterCondition::signature)
            .collect::<Vec<_>>()
            .join("|");
        let prefilter_index_key = format!("prefilter|{}|{}", resolved_form_id, prefilter_signature);
        let target_key = prefilter_conditions_key_for_origin(self, conditions);
        let needs_build = {
            let memo = index_memo.borrow();
            !memo.contains_key(&prefilter_index_key)
        };
        if needs_build {
            let mut built = HashMap::<String, Vec<usize>>::new();
            for (idx, record) in records.iter().enumerate() {
                let scoped = JsonResolver::new_with_context_and_memo(
                    record,
                    Some(self.origin),
                    self.foreign_by_form_id,
                    self.form_ref_to_id,
                    self.lookup_memo,
                    self.aggregate_memo,
                    self.aggregate_prefilter_index_memo,
                );
                let key = prefilter_conditions_key_for_record(&scoped, conditions);
                built.entry(key).or_default().push(idx);
            }
            index_memo.borrow_mut().insert(prefilter_index_key.clone(), built);
        }
        let memo = index_memo.borrow();
        memo.get(&prefilter_index_key)
            .and_then(|index| index.get(&target_key))
            .cloned()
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
                self.aggregate_prefilter_index_memo,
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
        let memo_key =
            aggregate_memo_key(self, &function, resolved_form_id, criteria, expression);
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            if let Some(hit) = memo.borrow().get(key) {
                return Ok(hit.clone());
            }
        }
        let prefilter_conditions = collect_prefilter_conditions(criteria);
        let prefilter_candidates =
            self.prefilter_candidate_indices(resolved_form_id, records, &prefilter_conditions);
        let criteria_is_blank = is_blank_criteria_expr(criteria);
        let mut scanned_count = 0usize;
        let mut criteria_match_count = 0usize;
        let mut expression_non_blank_count = 0usize;
        let mut values = Vec::new();
        let iter: Box<dyn Iterator<Item = &JsonValue>> = if let Some(indices) = prefilter_candidates.as_ref()
        {
            Box::new(indices.iter().filter_map(|idx| records.get(*idx)))
        } else {
            Box::new(records.iter())
        };
        for record in iter {
            scanned_count += 1;
            let scoped = JsonResolver::new_with_context_and_memo(
                record,
                Some(self.origin),
                self.foreign_by_form_id,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
                self.aggregate_prefilter_index_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }
            criteria_match_count += 1;
            let expression_value = evaluate_node(expression, &scoped)?;
            if form_id == "3.1A" && criteria_match_count <= 5 {
                tracing::debug!(
                    "aggregate match sample [{}]: IND.CCODE={:?}, DISAG_ADMIN2={:?}, DISAG_ADMIN2.REFCODE={:?}, DISAG_AGE_SEX={:?}, DISAG_AGE_SEX.REFCODE={:?}, DISAG_POPTYPE={:?}, DISAG_POPTYPE.REFCODE={:?}, DISAG_DISAB={:?}, DISAG_DISAB.REFCODE={:?}, AMOUNT_TGI={:?}, expr_value={:?}",
                    criteria_match_count,
                    record.get("IND.CCODE"),
                    record.get("DISAG_ADMIN2"),
                    record.get("DISAG_ADMIN2.REFCODE"),
                    record.get("DISAG_AGE_SEX"),
                    record.get("DISAG_AGE_SEX.REFCODE"),
                    record.get("DISAG_POPTYPE"),
                    record.get("DISAG_POPTYPE.REFCODE"),
                    record.get("DISAG_DISAB"),
                    record.get("DISAG_DISAB.REFCODE"),
                    record.get("AMOUNT_TGI"),
                    expression_value
                );
            }
            if !matches!(expression_value, Value::Null)
                && !matches!(expression_value, Value::String(ref s) if s.trim().is_empty())
            {
                expression_non_blank_count += 1;
            }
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

        let numeric_values = values
            .iter()
            .filter_map(non_blank_number)
            .collect::<Vec<f64>>();

        let result = match function.as_str() {
            "SUM" => {
                if numeric_values.is_empty() {
                    Value::Null
                } else {
                    Value::Number(numeric_values.iter().sum())
                }
            }
            "COUNT" => Value::Number(values.len() as f64),
            "MIN" => {
                if numeric_values.is_empty() {
                    Value::Null
                } else {
                    let min = numeric_values.iter().copied().fold(f64::INFINITY, f64::min);
                    Value::Number(min)
                }
            }
            "MAX" => {
                if numeric_values.is_empty() {
                    Value::Null
                } else {
                    let max = numeric_values
                        .iter()
                        .copied()
                        .fold(f64::NEG_INFINITY, f64::max);
                    Value::Number(max)
                }
            }
            "AVG" => {
                if numeric_values.is_empty() {
                    Value::Null
                } else {
                    let sum: f64 = numeric_values.iter().sum();
                    Value::Number(sum / numeric_values.len() as f64)
                }
            }
            _ => {
                return Err(FormulaError::Eval(format!(
                    "unsupported aggregate function '{}'",
                    function
                )));
            }
        };
        tracing::debug!(
            "aggregate debug: function={}, form_ref={}, resolved_form_id={}, scanned={}, criteria_matches={}, expr_values={}, expr_non_blank={}, numeric_values={}, result={:?}",
            function,
            form_id,
            resolved_form_id,
            scanned_count,
            criteria_match_count,
            values.len(),
            expression_non_blank_count,
            numeric_values.len(),
            result
        );
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            memo.borrow_mut().insert(key.clone(), result.clone());
        }
        Ok(result)
    }
}

fn non_blank_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => None,
        Value::String(v) if v.trim().is_empty() => None,
        _ => Some(number(value)),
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
    resolver: &JsonResolver<'_>,
    function: &str,
    resolved_form_id: &str,
    criteria: &CompiledExpr,
    expression: &CompiledExpr,
) -> Option<String> {
    let mut key = format!(
        "aggregate|{}|{}|{:?}|{:?}",
        function, resolved_form_id, criteria, expression
    );

    let mut originating_paths = HashSet::new();
    collect_originating_paths(criteria, &mut originating_paths);
    collect_originating_paths(expression, &mut originating_paths);

    if !originating_paths.is_empty() {
        let mut paths = originating_paths.into_iter().collect::<Vec<_>>();
        paths.sort();
        key.push_str("|origin:");
        for path in paths {
            key.push_str(&path.join("."));
            key.push('=');
            key.push_str(&format!("{:?};", resolver.resolve(&path, true)));
        }
    }
    Some(key)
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

/// Collects all originating (`@`) variable paths used by the expression subtree.
fn collect_originating_paths(expr: &CompiledExpr, out: &mut HashSet<Vec<String>>) {
    match expr {
        CompiledExpr::Literal(_) => {}
        CompiledExpr::Variable(path) => {
            if path.originating {
                out.insert(path.segments.to_vec());
            }
        }
        CompiledExpr::Unary { expr, .. } => collect_originating_paths(expr, out),
        CompiledExpr::Binary { left, right, .. } => {
            collect_originating_paths(left, out);
            collect_originating_paths(right, out);
        }
        CompiledExpr::Function { args, .. } => {
            for arg in args.iter() {
                collect_originating_paths(arg, out);
            }
        }
    }
}

#[derive(Clone)]
enum PrefilterRhs {
    OriginPath(Vec<String>),
    Literal(Value),
}

#[derive(Clone)]
struct PrefilterCondition {
    foreign_path: Vec<String>,
    rhs: PrefilterRhs,
}

impl PrefilterCondition {
    fn signature(&self) -> String {
        let rhs = match &self.rhs {
            PrefilterRhs::OriginPath(path) => format!("@{}", path.join(".")),
            PrefilterRhs::Literal(value) => format!("{:?}", value),
        };
        format!("{}=={}", self.foreign_path.join("."), rhs)
    }
}

fn collect_prefilter_conditions(criteria: &CompiledExpr) -> Vec<PrefilterCondition> {
    fn parse_prefilter_eq(left: &CompiledExpr, right: &CompiledExpr) -> Option<PrefilterCondition> {
        let foreign_path = match left {
            CompiledExpr::Variable(path) if !path.originating => path.segments.to_vec(),
            _ => return None,
        };
        let rhs = match right {
            CompiledExpr::Variable(path) if path.originating => {
                PrefilterRhs::OriginPath(path.segments.to_vec())
            }
            CompiledExpr::Literal(value) => PrefilterRhs::Literal(value.clone()),
            _ => return None,
        };
        Some(PrefilterCondition { foreign_path, rhs })
    }

    fn walk(expr: &CompiledExpr, out: &mut Vec<PrefilterCondition>) {
        if let CompiledExpr::Binary { left, op, right } = expr {
            match op {
                crate::formulas::BinaryOp::And => {
                    walk(left, out);
                    walk(right, out);
                }
                crate::formulas::BinaryOp::Eq => {
                    if let Some(cond) = parse_prefilter_eq(left, right) {
                        out.push(cond);
                    } else if let Some(cond) = parse_prefilter_eq(right, left) {
                        out.push(cond);
                    }
                }
                _ => {}
            }
        }
    }

    let mut out = Vec::new();
    walk(criteria, &mut out);
    out
}

fn prefilter_conditions_key_for_origin(
    resolver: &JsonResolver<'_>,
    conditions: &[PrefilterCondition],
) -> String {
    conditions
        .iter()
        .map(|cond| match &cond.rhs {
            PrefilterRhs::OriginPath(path) => value_match_key(&resolver.resolve(path, true)),
            PrefilterRhs::Literal(value) => value_match_key(value),
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn prefilter_conditions_key_for_record(
    resolver: &JsonResolver<'_>,
    conditions: &[PrefilterCondition],
) -> String {
    conditions
        .iter()
        .map(|cond| value_match_key(&resolver.resolve(&cond.foreign_path, false)))
        .collect::<Vec<_>>()
        .join("|")
}

fn value_match_key(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::String(v) => v.clone(),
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
