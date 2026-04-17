use serde_json::json;

use crate::formulas::{compile_formula, evaluate_compiled, FormulaCache, JsonResolver, Value};

fn eval_with_data(formula: &str, current: serde_json::Value, origin: serde_json::Value) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new(&current, Some(&origin));
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

#[test]
fn parser_respects_precedence() {
    let result = eval_with_data("1 + 2 * 3", json!({}), json!({}));
    assert_eq!(result, Value::Number(7.0));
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
fn nested_objects_are_not_resolved_for_dotted_references() {
    let result = eval_with_data("IND.MM.AGE", json!({"IND": {"MM": {"AGE": 40}}}), json!({}));
    assert_eq!(result, Value::Null);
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
fn formula_cache_reuses_compiled_instances() {
    let cache = FormulaCache::default();
    let first = cache.get_or_compile("1+1").expect("first compile");
    let second = cache.get_or_compile("1+1").expect("cached compile");
    assert!(std::sync::Arc::ptr_eq(&first, &second));
}
