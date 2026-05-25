//! [`FormulaResolver`] bridges compiled formulas to our data model; [`JsonResolver`] implements it
//! for `serde_json::Value` rows (current record, optional origin, foreign forms, memos).

use ahash::AHashMap;
use parking_lot::RwLock;
use serde_json::Value as JsonValue;

use crate::formulas::compiled::CompiledExpr;
use crate::formulas::error::FormulaError;
use crate::formulas::evaluator::evaluate_node;
use crate::formulas::mosaic::{apply_sumadj, apply_sumcpx, evaluate_mosaic_dimension_key, MosaicRow};
use crate::formulas::parser::Value;

const USE_AGGREGATE_PREFILTER_INDEX: bool = true;
const AGGREGATE_PREFILTER_MIN_ROWS: usize = 2000;

/// (resolved_form_id, criteria_ptr, expression_ptr)
pub type LookupKey = (String, usize, usize);

/// (function_name, resolved_form_id, criteria_ptr, expression_ptr)
pub type AggregateKey = (String, String, usize, usize);

/// (resolved_form_id, signature_string)
pub type PrefilterKey = (String, String);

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

    /// Nested group reduction: filter rows, aggregate by trailing group columns, then repeat.
    fn mosaic(
        &self,
        _form_id: &str,
        _criteria: &CompiledExpr,
        _expression: &CompiledExpr,
        _group_cols: &[CompiledExpr],
        _group_fns: &[String],
    ) -> Result<Value, FormulaError> {
        Ok(Value::Null)
    }
}

/// [`FormulaResolver`] backed by JSON objects for the “current” form row and optional related data.
pub struct JsonResolver<'a> {
    current: &'a JsonValue,
    origin: &'a JsonValue,
    foreign_by_form_id: Option<&'a AHashMap<String, Vec<JsonValue>>>,
    current_form_id: Option<&'a str>,
    current_form_records: Option<&'a Vec<JsonValue>>,
    form_ref_to_id: Option<&'a AHashMap<String, String>>,
    lookup_memo: Option<&'a RwLock<AHashMap<LookupKey, Value>>>,
    aggregate_memo: Option<&'a RwLock<AHashMap<AggregateKey, Value>>>,
    aggregate_prefilter_index_memo:
        Option<&'a RwLock<AHashMap<PrefilterKey, AHashMap<String, Vec<usize>>>>>,
    aggregate_prefilter_plan_memo: Option<&'a RwLock<AHashMap<usize, PrefilterPlan>>>,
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
        foreign_by_form_id: Option<&'a AHashMap<String, Vec<JsonValue>>>,
    ) -> Self {
        Self::new_with_context(current, origin, foreign_by_form_id, None)
    }

    /// Foreign rows plus `form_ref_to_id` so `LOOKUP("SomeLabel", …)` can resolve to a concrete id.
    pub fn new_with_context(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a AHashMap<String, Vec<JsonValue>>>,
        form_ref_to_id: Option<&'a AHashMap<String, String>>,
    ) -> Self {
        Self::new_with_context_and_memo(
            current,
            origin,
            foreign_by_form_id,
            None,
            None,
            form_ref_to_id,
            None,
            None,
            None,
            None,
        )
    }

    /// Full constructor used by the external-calculation runner: optional memos deduplicate nested lookups/aggregates.
    pub(crate) fn new_with_context_and_memo(
        current: &'a JsonValue,
        origin: Option<&'a JsonValue>,
        foreign_by_form_id: Option<&'a AHashMap<String, Vec<JsonValue>>>,
        current_form_id: Option<&'a str>,
        current_form_records: Option<&'a Vec<JsonValue>>,
        form_ref_to_id: Option<&'a AHashMap<String, String>>,
        lookup_memo: Option<&'a RwLock<AHashMap<LookupKey, Value>>>,
        aggregate_memo: Option<&'a RwLock<AHashMap<AggregateKey, Value>>>,
        aggregate_prefilter_index_memo: Option<
            &'a RwLock<AHashMap<PrefilterKey, AHashMap<String, Vec<usize>>>>,
        >,
        aggregate_prefilter_plan_memo: Option<&'a RwLock<AHashMap<usize, PrefilterPlan>>>,
    ) -> Self {
        Self {
            current,
            origin: origin.unwrap_or(current),
            foreign_by_form_id,
            current_form_id,
            current_form_records,
            form_ref_to_id,
            lookup_memo,
            aggregate_memo,
            aggregate_prefilter_index_memo,
            aggregate_prefilter_plan_memo,
        }
    }

    pub(crate) fn records_for_form(&self, resolved_form_id: &str) -> Option<&Vec<JsonValue>> {
        if self
            .current_form_id
            .is_some_and(|id| id == resolved_form_id)
        {
            return self.current_form_records;
        }
        self.foreign_by_form_id
            .and_then(|all| all.get(resolved_form_id))
    }

    pub(crate) fn foreign_by_form_id(&self) -> Option<&AHashMap<String, Vec<JsonValue>>> {
        self.foreign_by_form_id
    }

    pub(crate) fn form_ref_to_id(&self) -> Option<&AHashMap<String, String>> {
        self.form_ref_to_id
    }
}

impl JsonResolver<'_> {
    fn prefilter_candidate_indices(
        &self,
        resolved_form_id: &str,
        records: &Vec<JsonValue>,
        prefilter_plan: &PrefilterPlan,
    ) -> Option<Vec<usize>> {
        if prefilter_plan.conditions.is_empty() || records.len() < AGGREGATE_PREFILTER_MIN_ROWS {
            return None;
        }
        let index_memo = self.aggregate_prefilter_index_memo?;
        let prefilter_index_key = (
            resolved_form_id.to_string(),
            prefilter_plan.signature.clone(),
        );
        let target_key = prefilter_conditions_key_for_origin(self, &prefilter_plan.conditions);
        if index_memo.read().get(&prefilter_index_key).is_none() {
            let mut writer = index_memo.write();
            if !writer.contains_key(&prefilter_index_key) {
                let mut built = AHashMap::<String, Vec<usize>>::new();
                for (idx, record) in records.iter().enumerate() {
                    let key =
                        prefilter_conditions_key_for_record(record, &prefilter_plan.conditions);
                    built.entry(key).or_default().push(idx);
                }
                writer.insert(prefilter_index_key.clone(), built);
            }
        }
        let memo = index_memo.read();
        memo.get(&prefilter_index_key).map(|index| {
            // Important: a prefilter key miss means there are definitively no candidate rows,
            // so return an empty candidate set instead of falling back to full-table scan.
            index.get(&target_key).cloned().unwrap_or_default()
        })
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
        let records = match self.records_for_form(resolved_form_id) {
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
            if let Some(hit) = memo.read().get(key) {
                return Ok(hit.clone());
            }
        }

        let criteria_is_blank = is_blank_criteria_expr(criteria);
        for record in records.iter() {
            let scoped = JsonResolver::new_with_context_and_memo(
                record,
                Some(self.origin),
                self.foreign_by_form_id,
                self.current_form_id,
                self.current_form_records,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
                self.aggregate_prefilter_index_memo,
                self.aggregate_prefilter_plan_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }
            let expression_value = evaluate_node(expression, &scoped)?;
            if let (Some(key), Some(memo)) = (&memo_key, self.lookup_memo) {
                memo.write().insert(key.clone(), expression_value.clone());
            }
            return Ok(expression_value);
        }

        tracing::debug!("lookup: no match for form_id={}", form_id);
        if let (Some(key), Some(memo)) = (&memo_key, self.lookup_memo) {
            memo.write().insert(key.clone(), Value::Null);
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
        let records = match self.records_for_form(resolved_form_id) {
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
        let memo_key = aggregate_memo_key(self, &function, resolved_form_id, criteria, expression);
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            if let Some(hit) = memo.read().get(key) {
                return Ok(hit.clone());
            }
        }
        let prefilter_plan = self.collect_prefilter_plan_cached(criteria);
        let prefilter_candidates = if USE_AGGREGATE_PREFILTER_INDEX {
            self.prefilter_candidate_indices(resolved_form_id, records, &prefilter_plan)
        } else {
            None
        };
        let criteria_is_blank = is_blank_criteria_expr(criteria);
        let mut scanned_count = 0usize;
        let mut criteria_match_count = 0usize;
        let mut expression_non_blank_count = 0usize;
        let mut expression_value_count = 0usize;
        let mut numeric_value_count = 0usize;
        let mut numeric_sum = 0.0f64;
        let mut numeric_min = f64::INFINITY;
        let mut numeric_max = f64::NEG_INFINITY;
        let iter: Box<dyn Iterator<Item = &JsonValue>> =
            if let Some(indices) = prefilter_candidates.as_ref() {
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
                self.current_form_id,
                self.current_form_records,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
                self.aggregate_prefilter_index_memo,
                self.aggregate_prefilter_plan_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }
            criteria_match_count += 1;
            let expression_value = evaluate_node(expression, &scoped)?;
            expression_value_count += 1;
            if !matches!(expression_value, Value::Null)
                && !matches!(expression_value, Value::String(ref s) if s.trim().is_empty())
            {
                expression_non_blank_count += 1;
            }
            if let Some(v) = non_blank_number(&expression_value) {
                numeric_value_count += 1;
                numeric_sum += v;
                numeric_min = numeric_min.min(v);
                numeric_max = numeric_max.max(v);
            }
        }

        if criteria_match_count == 0 {
            tracing::trace!(
                "aggregate: no matching records function={}, form_ref={}, resolved_form_id={}, scanned={}",
                function,
                form_id,
                resolved_form_id,
                scanned_count
            );
            if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
                memo.write().insert(key.clone(), Value::Null);
            }
            return Ok(Value::Null);
        }

        let result = match function.as_str() {
            "SUM" => {
                if numeric_value_count == 0 {
                    Value::Null
                } else {
                    Value::Number(numeric_sum)
                }
            }
            "COUNT" => Value::Number(expression_value_count as f64),
            "MIN" => {
                if numeric_value_count == 0 {
                    Value::Null
                } else {
                    Value::Number(numeric_min)
                }
            }
            "MAX" => {
                if numeric_value_count == 0 {
                    Value::Null
                } else {
                    Value::Number(numeric_max)
                }
            }
            "AVG" => {
                if numeric_value_count == 0 {
                    Value::Null
                } else {
                    Value::Number(numeric_sum / numeric_value_count as f64)
                }
            }
            _ => {
                return Err(FormulaError::Eval(format!(
                    "unsupported aggregate function '{}'",
                    function
                )));
            }
        };
        tracing::trace!(
            "aggregate debug: function={}, form_ref={}, resolved_form_id={}, scanned={}, criteria_matches={}, expr_values={}, expr_non_blank={}, numeric_values={}, result={:?}",
            function,
            form_id,
            resolved_form_id,
            scanned_count,
            criteria_match_count,
            expression_value_count,
            expression_non_blank_count,
            numeric_value_count,
            result
        );
        if let (Some(key), Some(memo)) = (&memo_key, self.aggregate_memo) {
            memo.write().insert(key.clone(), result.clone());
        }
        Ok(result)
    }

    fn mosaic(
        &self,
        form_id: &str,
        criteria: &CompiledExpr,
        expression: &CompiledExpr,
        group_cols: &[CompiledExpr],
        group_fns: &[String],
    ) -> Result<Value, FormulaError> {
        if group_cols.is_empty() || group_cols.len() != group_fns.len() {
            return Err(FormulaError::Eval(
                "MOSAIC expects matching GroupCol/GroupFn pairs".to_string(),
            ));
        }

        let resolved_form_id = self
            .form_ref_to_id
            .and_then(|map| map.get(form_id))
            .map(String::as_str)
            .unwrap_or(form_id);
        let records = match self.records_for_form(resolved_form_id) {
            Some(records) => records,
            None => return Ok(Value::Null),
        };

        let criteria_is_blank = is_blank_criteria_expr(criteria);
        let mut rows = Vec::new();
        for record in records {
            let scoped = JsonResolver::new_with_context_and_memo(
                record,
                Some(self.origin),
                self.foreign_by_form_id,
                self.current_form_id,
                self.current_form_records,
                self.form_ref_to_id,
                self.lookup_memo,
                self.aggregate_memo,
                self.aggregate_prefilter_index_memo,
                self.aggregate_prefilter_plan_memo,
            );
            if !criteria_is_blank {
                let criteria_value = evaluate_node(criteria, &scoped)?;
                if !criteria_value.is_truthy() {
                    continue;
                }
            }

            let mut keys = Vec::with_capacity(group_cols.len());
            for group_col in group_cols {
                keys.push(evaluate_mosaic_dimension_key(group_col, &scoped)?);
            }
            let value = evaluate_node(expression, &scoped)?;
            rows.push(MosaicRow { keys, value });
        }

        if rows.is_empty() {
            return Ok(Value::Null);
        }

        for (stage_idx, function) in group_fns.iter().enumerate() {
            let function = normalize_mosaic_fn(function)?;
            let dimension_col = &group_cols[stage_idx];
            let mut grouped: AHashMap<String, Vec<&MosaicRow>> = AHashMap::new();
            for row in &rows {
                let group_key = mosaic_group_key(&row.keys[1..]);
                grouped.entry(group_key).or_default().push(row);
            }

            let mut reduced = Vec::with_capacity(grouped.len());
            for (_, members) in grouped {
                let result = apply_mosaic_function(function.as_str(), &members, dimension_col, self)?;
                let next_keys = members
                    .first()
                    .map(|row| row.keys[1..].to_vec())
                    .unwrap_or_default();
                reduced.push(MosaicRow {
                    keys: next_keys,
                    value: result,
                });
            }
            rows = reduced;
        }

        if rows.len() != 1 {
            return Err(FormulaError::Eval(
                "MOSAIC did not reduce to a single value".to_string(),
            ));
        }
        Ok(rows[0].value.clone())
    }
}

fn normalize_mosaic_fn(function: &str) -> Result<String, FormulaError> {
    let normalized = function.to_ascii_uppercase();
    match normalized.as_str() {
        "SUM" | "SUMADJ" | "SUMCPX" | "COUNT" | "MIN" | "MAX" | "AVG" | "AVERAGE" | "LATEST" => {
            Ok(normalized)
        }
        _ => Err(FormulaError::Eval(format!(
            "unsupported MOSAIC function '{}'",
            function
        ))),
    }
}

fn apply_mosaic_function(
    function: &str,
    rows: &[&MosaicRow],
    dimension_col: &CompiledExpr,
    resolver: &JsonResolver<'_>,
) -> Result<Value, FormulaError> {
    match function {
        "SUMADJ" => apply_sumadj(rows),
        "SUMCPX" => apply_sumcpx(rows, dimension_col, resolver),
        "SUM" => {
            let mut numeric_count = 0usize;
            let mut sum = 0.0;
            for row in rows {
                if let Some(v) = non_blank_number(&row.value) {
                    numeric_count += 1;
                    sum += v;
                }
            }
            if numeric_count == 0 {
                Ok(Value::Null)
            } else {
                Ok(Value::Number(sum))
            }
        }
        "COUNT" => Ok(Value::Number(rows.len() as f64)),
        "MIN" => {
            let mut best = f64::INFINITY;
            let mut found = false;
            for row in rows {
                if let Some(v) = non_blank_number(&row.value) {
                    found = true;
                    best = best.min(v);
                }
            }
            if found {
                Ok(Value::Number(best))
            } else {
                Ok(Value::Null)
            }
        }
        "MAX" => {
            let mut best = f64::NEG_INFINITY;
            let mut found = false;
            for row in rows {
                if let Some(v) = non_blank_number(&row.value) {
                    found = true;
                    best = best.max(v);
                }
            }
            if found {
                Ok(Value::Number(best))
            } else {
                Ok(Value::Null)
            }
        }
        "AVG" | "AVERAGE" => {
            let mut numeric_count = 0usize;
            let mut sum = 0.0;
            for row in rows {
                if let Some(v) = non_blank_number(&row.value) {
                    numeric_count += 1;
                    sum += v;
                }
            }
            if numeric_count == 0 {
                Ok(Value::Null)
            } else {
                Ok(Value::Number(sum / numeric_count as f64))
            }
        }
        "LATEST" => {
            let mut best_row: Option<&MosaicRow> = None;
            for row in rows {
                let Some(latest_key) = row.keys.first() else {
                    continue;
                };
                let Some(current_best) = best_row else {
                    best_row = Some(*row);
                    continue;
                };
                if compare_latest_keys(latest_key, &current_best.keys[0]).is_gt() {
                    best_row = Some(*row);
                }
            }
            Ok(best_row
                .map(|row| row.value.clone())
                .unwrap_or(Value::Null))
        }
        _ => Err(FormulaError::Eval(format!(
            "unsupported MOSAIC function '{}'",
            function
        ))),
    }
}

fn compare_latest_keys(left: &Value, right: &Value) -> std::cmp::Ordering {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        }
        (Value::String(a), Value::String(b)) => match (month_order(a), month_order(b)) {
            (Some(am), Some(bm)) => am.cmp(&bm),
            _ => a.cmp(b),
        },
        _ => latest_rank(left).cmp(&latest_rank(right)),
    }
}

fn latest_rank(value: &Value) -> i64 {
    match value {
        Value::Number(v) => *v as i64,
        Value::String(s) => {
            let trimmed = s.trim();
            if let Ok(v) = trimmed.parse::<i64>() {
                return v;
            }
            month_order(trimmed).unwrap_or_default() as i64
        }
        Value::Bool(v) => i64::from(*v),
        Value::Null => 0,
    }
}

fn month_order(input: &str) -> Option<u8> {
    match input.to_ascii_uppercase().as_str() {
        "JAN" | "JANUARY" => Some(1),
        "FEB" | "FEBRUARY" => Some(2),
        "MAR" | "MARCH" => Some(3),
        "APR" | "APRIL" => Some(4),
        "MAY" => Some(5),
        "JUN" | "JUNE" => Some(6),
        "JUL" | "JULY" => Some(7),
        "AUG" | "AUGUST" => Some(8),
        "SEP" | "SEPT" | "SEPTEMBER" => Some(9),
        "OCT" | "OCTOBER" => Some(10),
        "NOV" | "NOVEMBER" => Some(11),
        "DEC" | "DECEMBER" => Some(12),
        _ => None,
    }
}

fn mosaic_group_key(values: &[Value]) -> String {
    let mut key = String::new();
    for value in values {
        let part = value_match_key(value);
        key.push_str(&part.len().to_string());
        key.push(':');
        key.push_str(&part);
        key.push('|');
    }
    key
}

impl JsonResolver<'_> {
    fn collect_prefilter_plan_cached(&self, criteria: &CompiledExpr) -> PrefilterPlan {
        let criteria_key = (criteria as *const CompiledExpr) as usize;
        if let Some(memo) = self.aggregate_prefilter_plan_memo {
            if let Some(hit) = memo.read().get(&criteria_key) {
                return hit.clone();
            }
            let built = PrefilterPlan::from_criteria(criteria);
            memo.write().insert(criteria_key, built.clone());
            return built;
        }
        PrefilterPlan::from_criteria(criteria)
    }
}

pub(crate) fn non_blank_number(value: &Value) -> Option<f64> {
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
#[inline]
fn lookup_memo_key(
    resolved_form_id: &str,
    criteria: &CompiledExpr,
    expression: &CompiledExpr,
) -> Option<LookupKey> {
    if contains_originating_ref(criteria) || contains_originating_ref(expression) {
        return None;
    }
    Some((
        resolved_form_id.to_string(),
        criteria as *const _ as usize,
        expression as *const _ as usize,
    ))
}

/// Cache key for `AGGREGATE` when criteria/expression do not reference `@`.
#[inline]
fn aggregate_memo_key(
    _resolver: &JsonResolver<'_>,
    function: &str,
    resolved_form_id: &str,
    criteria: &CompiledExpr,
    expression: &CompiledExpr,
) -> Option<AggregateKey> {
    // Origin-dependent aggregate keys are expensive to build and often low-hit; skip memoization.
    if contains_originating_ref(criteria) || contains_originating_ref(expression) {
        return None;
    }
    Some((
        function.to_string(),
        resolved_form_id.to_string(),
        criteria as *const _ as usize,
        expression as *const _ as usize,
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

#[derive(Clone)]
enum PrefilterRhs {
    OriginPath {
        segments: Vec<String>,
        dotted: String,
    },
    Literal(Value),
}

#[derive(Clone)]
pub(crate) struct PrefilterCondition {
    foreign_path: Vec<String>,
    foreign_dotted: String,
    rhs: PrefilterRhs,
}

impl PrefilterCondition {
    fn signature(&self) -> String {
        let rhs = match &self.rhs {
            PrefilterRhs::OriginPath { dotted, .. } => format!("@{}", dotted),
            PrefilterRhs::Literal(value) => format!("{:?}", value),
        };
        format!("{}=={}", self.foreign_dotted, rhs)
    }
}

#[derive(Clone)]
pub(crate) struct PrefilterPlan {
    signature: String,
    conditions: Vec<PrefilterCondition>,
}

impl PrefilterPlan {
    fn from_criteria(criteria: &CompiledExpr) -> Self {
        let conditions = collect_prefilter_conditions(criteria);
        let signature = conditions
            .iter()
            .map(PrefilterCondition::signature)
            .collect::<Vec<_>>()
            .join("|");
        Self {
            signature,
            conditions,
        }
    }
}

fn collect_prefilter_conditions(criteria: &CompiledExpr) -> Vec<PrefilterCondition> {
    fn parse_prefilter_eq(left: &CompiledExpr, right: &CompiledExpr) -> Option<PrefilterCondition> {
        let foreign_path = match left {
            CompiledExpr::Variable(path) if !path.originating => path.segments.to_vec(),
            _ => return None,
        };
        let foreign_dotted = foreign_path.join(".");
        let rhs = match right {
            CompiledExpr::Variable(path) if path.originating => PrefilterRhs::OriginPath {
                segments: path.segments.to_vec(),
                dotted: path.segments.join("."),
            },
            CompiledExpr::Literal(value) => PrefilterRhs::Literal(value.clone()),
            _ => return None,
        };
        Some(PrefilterCondition {
            foreign_path,
            foreign_dotted,
            rhs,
        })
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
    let mut key = String::new();
    for (idx, cond) in conditions.iter().enumerate() {
        if idx > 0 {
            key.push('|');
        }
        let part = match &cond.rhs {
            PrefilterRhs::OriginPath { segments, dotted } => {
                value_match_key(&resolve_from_json(resolver.origin, dotted, segments))
            }
            PrefilterRhs::Literal(value) => value_match_key(value),
        };
        key.push_str(&part);
    }
    key
}

fn prefilter_conditions_key_for_record(
    record: &JsonValue,
    conditions: &[PrefilterCondition],
) -> String {
    let mut key = String::new();
    for (idx, cond) in conditions.iter().enumerate() {
        if idx > 0 {
            key.push('|');
        }
        let part = value_match_key(&resolve_from_json(
            record,
            cond.foreign_dotted.as_str(),
            &cond.foreign_path,
        ));
        key.push_str(&part);
    }
    key
}

fn resolve_from_json(source: &JsonValue, dotted: &str, path: &[String]) -> Value {
    if let Some(value) = source.get(dotted) {
        return json_to_value(value);
    }
    let mut cursor = source;
    for segment in path {
        match cursor {
            JsonValue::Object(map) => match map.get(segment) {
                Some(next) => cursor = next,
                None => return Value::Null,
            },
            _ => return Value::Null,
        }
    }
    json_to_value(cursor)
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
