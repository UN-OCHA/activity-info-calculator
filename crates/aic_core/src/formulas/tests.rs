//! Unit tests for parsing, compilation, [`JsonResolver`], and `LOOKUP` / `AGGREGATE` behavior.

use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

use crate::formulas::{compile_formula, evaluate_compiled, FormulaCache, JsonResolver, Value};

fn eval_with_data(formula: &str, current: serde_json::Value, origin: serde_json::Value) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new(&current, Some(&origin));
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

fn eval_with_foreign_data(
    formula: &str,
    current: serde_json::Value,
    origin: serde_json::Value,
    foreign: HashMap<String, Arc<Vec<serde_json::Value>>>,
) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new_with_foreign(&current, Some(&origin), Some(&foreign));
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

fn eval_with_foreign_data_and_form_refs(
    formula: &str,
    current: serde_json::Value,
    origin: serde_json::Value,
    foreign: HashMap<String, Arc<Vec<serde_json::Value>>>,
    form_ref_to_id: HashMap<String, String>,
) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new_with_context(
        &current,
        Some(&origin),
        Some(&foreign),
        Some(&form_ref_to_id),
    );
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

#[test]
fn parser_respects_precedence() {
    let result = eval_with_data("1 + 2 * 3", json!({}), json!({}));
    assert_eq!(result, Value::Number(7.0));
}

#[test]
fn unary_minus_applies_to_variables_and_parenthesized_expressions() {
    let variable_result = eval_with_data("-IND.MM.AGE", json!({"IND.MM.AGE": 40}), json!({}));
    assert_eq!(variable_result, Value::Number(-40.0));

    let group_result = eval_with_data("-(1 + 2) * 3", json!({}), json!({}));
    assert_eq!(group_result, Value::Number(-9.0));
}

#[test]
fn resolves_flat_dotted_numeric_reference() {
    let result = eval_with_data("IND.MM.AGE + 2", json!({"IND.MM.AGE": 40}), json!({}));
    assert_eq!(result, Value::Number(42.0));
}

#[test]
fn missing_flat_dotted_reference_returns_null() {
    let result = eval_with_data("IND.MM.UNKNOWN", json!({"IND.MM.AGE": 10}), json!({}));
    assert_eq!(result, Value::Null);
}

#[test]
fn nested_objects_are_resolved_for_dotted_references() {
    let result = eval_with_data("IND.MM.AGE", json!({"IND": {"MM": {"AGE": 40}}}), json!({}));
    assert_eq!(result, Value::Number(40.0));
}

#[test]
fn flat_key_lookup_takes_precedence_over_nested_traversal() {
    let result = eval_with_data(
        "IND.MM.AGE",
        json!({
            "IND.MM.AGE": 41,
            "IND": {"MM": {"AGE": 40}}
        }),
        json!({}),
    );
    assert_eq!(result, Value::Number(41.0));
}

#[test]
fn resolves_flat_dotted_field_identifier() {
    let result = eval_with_data(
        "IND.MM.REFCODE == \"COSTIND\"",
        json!({"IND.MM.REFCODE": "COSTIND"}),
        json!({}),
    );
    assert_eq!(result, Value::Bool(true));
}

#[test]
fn originating_reference_reads_origin_data() {
    let result = eval_with_data(
        "@IND.MM.AGE + IND.MM.AGE",
        json!({"IND.MM.AGE": 2}),
        json!({"IND.MM.AGE": 40}),
    );
    assert_eq!(result, Value::Number(42.0));
}

#[test]
fn short_circuit_and_does_not_touch_rhs() {
    let result = eval_with_data("false && (1 / 0)", json!({}), json!({}));
    assert_eq!(result, Value::Bool(false));
}

#[test]
fn core_functions_work() {
    let result = eval_with_data(
        "IF(ISNUMBER(IND.MM.AGE), CONCAT(\"age:\", IND.MM.AGE), \"none\")",
        json!({"IND.MM.AGE": 7}),
        json!({}),
    );
    assert_eq!(result, Value::String("age:7".to_string()));
}

#[test]
fn json_resolver_lookup_scans_foreign_records() {
    let mut foreign = HashMap::new();
    foreign.insert(
        "FORM1".to_string(),
        Arc::new(vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 42}),
        ]),
    );
    let result = eval_with_foreign_data(
        "LOOKUP(\"FORM1\", DISAG_ADMIN2.REFCODE == @DISAG_ADMIN2.REFCODE, AMOUNT_TGI * 2)",
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        foreign,
    );
    assert_eq!(result, Value::Number(84.0));
}

#[test]
fn json_resolver_aggregate_scans_foreign_records() {
    let mut foreign = HashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        Arc::new(vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 5}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 50}),
        ]),
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(\"SUM\", \"FORM2\", DISAG_ADMIN2.REFCODE == @DISAG_ADMIN2.REFCODE, AMOUNT_TGI * 2)",
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        foreign,
    );
    assert_eq!(result, Value::Number(30.0));
}

#[test]
fn json_resolver_supports_form_ref_aliases() {
    let mut foreign = HashMap::new();
    foreign.insert(
        "FORM1-ID".to_string(),
        Arc::new(vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 42}),
        ]),
    );
    let mut form_ref_to_id = HashMap::new();
    form_ref_to_id.insert("FORM1-PREFIX".to_string(), "FORM1-ID".to_string());
    let result = eval_with_foreign_data_and_form_refs(
        "LOOKUP(\"FORM1-PREFIX\", DISAG_ADMIN2.REFCODE == @DISAG_ADMIN2.REFCODE, AMOUNT_TGI * 2)",
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        foreign,
        form_ref_to_id,
    );
    assert_eq!(result, Value::Number(84.0));
}

#[test]
fn json_resolver_lookup_allows_blank_criteria() {
    let mut foreign = HashMap::new();
    foreign.insert(
        "FORM1".to_string(),
        Arc::new(vec![
            json!({"AMOUNT_TGI": 10}),
            json!({"AMOUNT_TGI": 42}),
        ]),
    );
    let result = eval_with_foreign_data(
        "LOOKUP(\"FORM1\", \"\", AMOUNT_TGI * 2)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Number(20.0));
}

#[test]
fn json_resolver_aggregate_allows_blank_criteria() {
    let mut foreign = HashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        Arc::new(vec![
            json!({"AMOUNT_TGI": 10}),
            json!({"AMOUNT_TGI": 5}),
            json!({"AMOUNT_TGI": 50}),
        ]),
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(\"SUM\", \"FORM2\", \"\", AMOUNT_TGI * 2)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Number(130.0));
}

#[test]
fn formula_cache_reuses_compiled_instances() {
    let cache = FormulaCache::default();
    let first = cache.get_or_compile("1+1").expect("first compile");
    let second = cache.get_or_compile("1+1").expect("cached compile");
    assert!(std::sync::Arc::ptr_eq(&first, &second));
}
