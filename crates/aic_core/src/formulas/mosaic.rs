//! MOSAIC reduction helpers: [`SUMADJ`], [`SUMCPX`], and shared dimension aggregation.

use std::collections::{HashMap, HashSet, VecDeque};

use ahash::AHashMap;
use serde_json::Value as JsonValue;

use crate::formulas::compiled::CompiledExpr;
use crate::formulas::error::FormulaError;
use crate::formulas::evaluator::evaluate_node;
use crate::formulas::parser::Value;
use crate::formulas::resolver::{non_blank_number, FormulaResolver, JsonResolver};

pub(crate) const FINAL_SUMCPX_GROUP: &str = "__FINAL__";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SumComplexFn {
    Max,
    Sum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SumComplexGroupDef {
    pub fn_type: SumComplexFn,
    pub next_group: Option<String>,
}

pub(crate) struct MosaicRow {
    pub keys: Vec<Value>,
    pub value: Value,
}

/// Reference field code when `group_col` is a simple non-originating variable (e.g. `POPTYPE`).
pub(crate) fn reference_field_code(group_col: &CompiledExpr) -> Option<&str> {
    match group_col {
        CompiledExpr::Variable(path) if !path.originating && path.segments.len() == 1 => {
            Some(path.segments[0].as_str())
        }
        _ => None,
    }
}

pub(crate) fn is_blank_dimension_key(value: &Value) -> bool {
    matches!(value, Value::Null)
        || matches!(value, Value::String(s) if s.trim().is_empty())
}

/// Max per dimension key (including blank), sum non-blank maxes, then max with blank max.
pub(crate) fn apply_sumadj(rows: &[&MosaicRow]) -> Result<Value, FormulaError> {
    let mut max_by_dim: HashMap<String, f64> = HashMap::new();
    for row in rows {
        let dim_key = dimension_key(row);
        let Some(v) = non_blank_number(&row.value) else {
            continue;
        };
        max_by_dim
            .entry(dim_key)
            .and_modify(|current| *current = current.max(v))
            .or_insert(v);
    }

    let blank_max = max_by_dim.remove("");
    let non_blank_sum: f64 = max_by_dim.values().sum();
    match blank_max {
        Some(blank) => Ok(Value::Number(non_blank_sum.max(blank))),
        None if max_by_dim.is_empty() => Ok(Value::Null),
        None => Ok(Value::Number(non_blank_sum)),
    }
}

pub(crate) fn apply_sumcpx(
    rows: &[&MosaicRow],
    dimension_col: &CompiledExpr,
    resolver: &JsonResolver<'_>,
) -> Result<Value, FormulaError> {
    let Some(field_code) = reference_field_code(dimension_col) else {
        return apply_sumadj(rows);
    };
    let sum_complex_groups = resolver.discover_sum_complex_groups();
    if sum_complex_groups.is_empty() || !resolver.reference_form_has_sumcpxgroup(field_code) {
        return apply_sumadj(rows);
    }

    let mut max_by_dim: HashMap<String, f64> = HashMap::new();
    for row in rows {
        let dim_key = dimension_key(row);
        let Some(v) = non_blank_number(&row.value) else {
            continue;
        };
        max_by_dim
            .entry(dim_key)
            .and_modify(|current| *current = current.max(v))
            .or_insert(v);
    }

    let blank_max = max_by_dim.remove("");
    let mut group_values: HashMap<String, Vec<f64>> = HashMap::new();

    for (dim_key, value) in max_by_dim {
        if is_blank_dimension_key(&Value::String(dim_key.clone())) {
            continue;
        }
        let Some(group_code) = resolver.lookup_sumcpx_group(field_code, &dim_key) else {
            continue;
        };
        if group_code.trim().is_empty() {
            continue;
        }
        group_values
            .entry(group_code)
            .or_default()
            .push(value);
    }

    let Some(aggregated) = run_sumcpx_group_pipeline(&group_values, &sum_complex_groups) else {
        return apply_sumadj(rows);
    };

    match blank_max {
        Some(blank) => Ok(Value::Number(aggregated.max(blank))),
        None => Ok(Value::Number(aggregated)),
    }
}

fn dimension_key(row: &MosaicRow) -> String {
    match row.keys.first() {
        Some(value) => value_match_key(value),
        None => String::new(),
    }
}

/// Evaluates a MOSAIC dimension column, falling back to `{field}.REFCODE` for reference fields.
pub(crate) fn evaluate_mosaic_dimension_key(
    group_col: &CompiledExpr,
    resolver: &JsonResolver<'_>,
) -> Result<Value, FormulaError> {
    let value = evaluate_node(group_col, resolver)?;
    if !is_blank_dimension_key(&value) {
        return Ok(value);
    }
    let Some(field_code) = reference_field_code(group_col) else {
        return Ok(value);
    };
    let refcode = resolver.resolve(&[field_code.to_string(), "REFCODE".to_string()], false);
    if !is_blank_dimension_key(&refcode) {
        return Ok(refcode);
    }
    Ok(value)
}

fn value_match_key(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::String(v) => v.clone(),
    }
}

fn run_sumcpx_group_pipeline(
    initial: &HashMap<String, Vec<f64>>,
    defs: &AHashMap<String, SumComplexGroupDef>,
) -> Option<f64> {
    if initial.is_empty() {
        return None;
    }

    let mut buckets = initial.clone();
    let order = sumcpx_processing_order(&buckets, defs);
    for group_id in order {
        let Some(values) = buckets.remove(&group_id) else {
            continue;
        };
        if values.is_empty() {
            continue;
        }
        let def = defs.get(&group_id);
        let aggregated = apply_sumcpx_fn(def.map(|d| d.fn_type).unwrap_or(SumComplexFn::Sum), &values);
        let next = resolve_next_group(def.and_then(|d| d.next_group.as_deref()), defs, &group_id);
        buckets.entry(next).or_default().push(aggregated);
    }

    if let Some(final_vals) = buckets.remove(FINAL_SUMCPX_GROUP) {
        return final_vals.iter().copied().reduce(f64::max);
    }
    buckets
        .values()
        .flatten()
        .copied()
        .reduce(f64::max)
}

fn resolve_next_group(
    next: Option<&str>,
    defs: &AHashMap<String, SumComplexGroupDef>,
    from: &str,
) -> String {
    let Some(raw) = next.map(str::trim).filter(|s| !s.is_empty()) else {
        return FINAL_SUMCPX_GROUP.to_string();
    };
    if raw == from {
        return FINAL_SUMCPX_GROUP.to_string();
    }
    if !defs.contains_key(raw) {
        return FINAL_SUMCPX_GROUP.to_string();
    }
    raw.to_string()
}

fn sumcpx_processing_order(
    initial: &HashMap<String, Vec<f64>>,
    defs: &AHashMap<String, SumComplexGroupDef>,
) -> Vec<String> {
    let mut nodes = HashSet::new();
    for group in initial.keys() {
        nodes.insert(group.clone());
        collect_reachable_groups(group, defs, &mut nodes);
    }

    let mut indegree: HashMap<String, usize> = HashMap::new();
    for node in &nodes {
        indegree.entry(node.clone()).or_insert(0);
    }
    for node in &nodes {
        let Some(def) = defs.get(node) else {
            continue;
        };
        let next = resolve_next_group(def.next_group.as_deref(), defs, node);
        if next == FINAL_SUMCPX_GROUP || !nodes.contains(&next) {
            continue;
        }
        *indegree.entry(next).or_default() += 1;
    }

    let mut queue: VecDeque<String> = nodes
        .iter()
        .filter(|node| indegree.get(*node).copied().unwrap_or(0) == 0)
        .cloned()
        .collect();
    let mut order = Vec::new();
    let mut seen = HashSet::new();

    while let Some(node) = queue.pop_front() {
        if !seen.insert(node.clone()) {
            continue;
        }
        order.push(node.clone());
        let Some(def) = defs.get(&node) else {
            continue;
        };
        let next = resolve_next_group(def.next_group.as_deref(), defs, &node);
        if next == FINAL_SUMCPX_GROUP || !nodes.contains(&next) {
            continue;
        }
        let entry = indegree.get_mut(&next).expect("next group in indegree map");
        *entry = entry.saturating_sub(1);
        if *entry == 0 {
            queue.push_back(next);
        }
    }

    for node in nodes {
        if !seen.contains(&node) {
            order.push(node);
        }
    }
    order
}

fn collect_reachable_groups(
    start: &str,
    defs: &AHashMap<String, SumComplexGroupDef>,
    out: &mut HashSet<String>,
) {
    let mut stack = vec![start.to_string()];
    let mut visiting = HashSet::new();
    while let Some(node) = stack.pop() {
        if !out.insert(node.clone()) {
            continue;
        }
        if !visiting.insert(node.clone()) {
            continue;
        }
        let Some(def) = defs.get(&node) else {
            continue;
        };
        let next = resolve_next_group(def.next_group.as_deref(), defs, &node);
        if next != FINAL_SUMCPX_GROUP {
            stack.push(next);
        }
    }
}

fn apply_sumcpx_fn(fn_type: SumComplexFn, values: &[f64]) -> f64 {
    match fn_type {
        SumComplexFn::Sum => values.iter().sum(),
        SumComplexFn::Max => values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max),
    }
}

impl JsonResolver<'_> {
    pub(crate) fn discover_sum_complex_groups(&self) -> AHashMap<String, SumComplexGroupDef> {
        let mut out = AHashMap::new();
        let Some(foreign) = self.foreign_by_form_id() else {
            return out;
        };
        for records in foreign.values() {
            if records.is_empty() {
                continue;
            }
            if !record_has_sumcpx_shape(&records[0]) {
                continue;
            }
            for record in records {
                if let Some(def) = parse_sum_complex_group_record(record) {
                    out.insert(def.0, def.1);
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        out
    }

    pub(crate) fn reference_form_has_sumcpxgroup(&self, field_code: &str) -> bool {
        let form_ids = self.candidate_reference_form_ids(field_code);
        for form_id in form_ids {
            let Some(records) = self.records_for_form(form_id.as_str()) else {
                continue;
            };
            for record in records {
                if json_has_field(record, "SUMCPXGROUP") {
                    return true;
                }
            }
        }
        false
    }

    pub(crate) fn lookup_sumcpx_group(&self, field_code: &str, dimension_refcode: &str) -> Option<String> {
        for form_id in self.candidate_reference_form_ids(field_code) {
            let records = self.records_for_form(form_id.as_str())?;
            for record in records {
                let record_ref = json_string_field(record, "REFCODE")?;
                if record_ref != dimension_refcode {
                    continue;
                }
                return json_string_field(record, "SUMCPXGROUP");
            }
        }
        None
    }

    fn candidate_reference_form_ids(&self, field_code: &str) -> Vec<String> {
        if let Some(map) = self.form_ref_to_id() {
            if let Some(id) = map.get(field_code) {
                return vec![id.clone()];
            }
        }
        let Some(foreign) = self.foreign_by_form_id() else {
            return Vec::new();
        };
        foreign
            .iter()
            .filter(|(_, records)| is_dimension_reference_form(records))
            .map(|(form_id, _)| form_id.clone())
            .collect()
    }
}

fn is_dimension_reference_form(records: &[JsonValue]) -> bool {
    records
        .first()
        .is_some_and(|record| json_has_field(record, "SUMCPXGROUP") && !record_has_sumcpx_shape(record))
}

fn record_has_sumcpx_shape(record: &JsonValue) -> bool {
    json_has_field(record, "FN") && json_has_field(record, "NEXTGROUP") && json_has_field(record, "REFCODE")
}

fn parse_sum_complex_group_record(record: &JsonValue) -> Option<(String, SumComplexGroupDef)> {
    let reftype = json_string_field(record, "REFCODE")?;
    let fn_type = parse_sum_complex_fn(&json_string_field(record, "FN")?)?;
    let next_group = json_string_field(record, "NEXTGROUP").filter(|s| !s.trim().is_empty());
    Some((
        reftype,
        SumComplexGroupDef { fn_type, next_group },
    ))
}

fn parse_sum_complex_fn(raw: &str) -> Option<SumComplexFn> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "MAX" => Some(SumComplexFn::Max),
        "SUM" => Some(SumComplexFn::Sum),
        _ => None,
    }
}

fn json_has_field(record: &JsonValue, field: &str) -> bool {
    json_string_field(record, field).is_some()
}

fn json_string_field(record: &JsonValue, field: &str) -> Option<String> {
    let direct = record.get(field).and_then(|v| v.as_str()).map(str::to_string);
    if direct.is_some() {
        return direct;
    }
    record
        .get(field)
        .and_then(|nested| nested.get("REFCODE").and_then(|v| v.as_str()))
        .map(str::to_string)
        .or_else(|| {
            record
                .get(format!("{field}.REFCODE"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formulas::compiled::compile_expression;
    use crate::formulas::parser::parse_expression;

    fn row(dim: &str, value: f64) -> MosaicRow {
        MosaicRow {
            keys: vec![Value::String(dim.to_string())],
            value: Value::Number(value),
        }
    }

    fn blank_row(value: f64) -> MosaicRow {
        MosaicRow {
            keys: vec![Value::Null],
            value: Value::Number(value),
        }
    }

    #[test]
    fn sumadj_dedupes_duplicate_dimension_values() {
        let rows = [row("A1", 10.0), row("A1", 99.0), row("A2", 12.0)];
        let refs: Vec<&MosaicRow> = rows.iter().collect();
        let result = apply_sumadj(&refs).expect("sumadj");
        assert_eq!(result, Value::Number(111.0));
    }

    #[test]
    fn sumadj_avoids_subtotal_double_count() {
        let rows = [
            row("A1", 10.0),
            row("A2", 12.0),
            row("A3", 14.0),
            blank_row(36.0),
        ];
        let refs: Vec<&MosaicRow> = rows.iter().collect();
        let result = apply_sumadj(&refs).expect("sumadj");
        assert_eq!(result, Value::Number(36.0));
    }

    #[test]
    fn sumadj_prefers_higher_subtotal_when_adjusted_up() {
        let rows = [row("A1", 10.0), row("A2", 12.0), row("A3", 14.0), blank_row(40.0)];
        let refs: Vec<&MosaicRow> = rows.iter().collect();
        let result = apply_sumadj(&refs).expect("sumadj");
        assert_eq!(result, Value::Number(40.0));
    }

    #[test]
    fn sumcpx_worked_example_matches_max_of_sums() {
        let defs = AHashMap::from([
            (
                "S".to_string(),
                SumComplexGroupDef {
                    fn_type: SumComplexFn::Max,
                    next_group: Some("A".to_string()),
                },
            ),
            (
                "A".to_string(),
                SumComplexGroupDef {
                    fn_type: SumComplexFn::Sum,
                    next_group: Some("T".to_string()),
                },
            ),
            (
                "B".to_string(),
                SumComplexGroupDef {
                    fn_type: SumComplexFn::Sum,
                    next_group: Some("T".to_string()),
                },
            ),
            (
                "T".to_string(),
                SumComplexGroupDef {
                    fn_type: SumComplexFn::Max,
                    next_group: None,
                },
            ),
        ]);
        let initial = HashMap::from([
            ("A".to_string(), vec![1.0, 2.0]),
            ("S".to_string(), vec![3.0, 4.0]),
            ("B".to_string(), vec![5.0, 6.0]),
        ]);
        let result = run_sumcpx_group_pipeline(&initial, &defs).expect("pipeline");
        // MAX(3,4)=7 -> A: SUM(1,2,7)=10; B: SUM(5,6)=11; T: MAX(10,11)=11
        assert_eq!(result, 11.0);
    }

    #[test]
    fn reference_field_code_accepts_simple_variable_only() {
        let parsed = parse_expression("POPTYPE").expect("parse");
        let compiled = compile_expression(parsed).expect("compile");
        assert_eq!(reference_field_code(&compiled.root), Some("POPTYPE"));
        let parsed = parse_expression("POPTYPE.REFCODE == \"REF\"").expect("parse");
        let compiled = compile_expression(parsed).expect("compile");
        assert_eq!(reference_field_code(&compiled.root), None);
    }
}
