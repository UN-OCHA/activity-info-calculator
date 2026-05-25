//! Unit tests for parsing, compilation, [`JsonResolver`], and `LOOKUP` / `AGGREGATE` behavior.

use crate::formulas::{
    compile_formula, evaluate_compiled, FormulaCache, FormulaError, JsonResolver, Value,
};
use ahash::AHashMap;
use serde_json::json;
use std::sync::Arc;

fn eval_with_data(formula: &str, current: serde_json::Value, origin: serde_json::Value) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new(&current, Some(&origin));
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

fn eval_with_foreign_data(
    formula: &str,
    current: serde_json::Value,
    origin: serde_json::Value,
    foreign: AHashMap<String, Vec<serde_json::Value>>,
) -> Value {
    let compiled = compile_formula(formula).expect("formula should compile");
    let resolver = JsonResolver::new_with_foreign(&current, Some(&origin), Some(&foreign));
    evaluate_compiled(&compiled, &resolver).expect("formula should evaluate")
}

fn eval_with_foreign_data_and_form_refs(
    formula: &str,
    current: serde_json::Value,
    origin: serde_json::Value,
    foreign: AHashMap<String, Vec<serde_json::Value>>,
    form_ref_to_id: AHashMap<String, String>,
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
fn not_function_alias_matches_unary_not_operator() {
    let from_operator = eval_with_data("!IND.MM.AGE", json!({"IND.MM.AGE": 0}), json!({}));
    let from_function = eval_with_data("NOT(IND.MM.AGE)", json!({"IND.MM.AGE": 0}), json!({}));
    assert_eq!(from_operator, from_function);
    assert_eq!(from_function, Value::Bool(true));
}

#[test]
fn unknown_function_fails_during_compile() {
    let err = compile_formula("BOGUS(1)").expect_err("unknown function should fail compile");
    assert_eq!(
        err,
        FormulaError::UnknownFunction {
            name: "BOGUS".to_string()
        }
    );
}

#[test]
fn malformed_aggregate_expression_fails_compile() {
    let formula = "AGGREGATE(\"SUM\", \"3.1A\", IND.CCODE=@IND.CCODE && DISAG_ADMIN2 == @DISAG_ADMIN2 && (!ISBLANK(DISAG_AGE_SEX) || !ISBLANK(DISAG_POPTYPE) || !ISBLANK(DISAG_DISAB), AMOUNT_TGI)";
    let err = compile_formula(formula).expect_err("malformed expression should fail compile");
    assert!(matches!(err, FormulaError::Parse { .. }));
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
fn min_max_scalar_functions_work() {
    assert_eq!(
        eval_with_data("MAX(1, 5, 3)", json!({}), json!({})),
        Value::Number(5.0)
    );
    assert_eq!(
        eval_with_data("MIN(AMOUNT_XVCM, AMOUNT_MEA)", json!({"AMOUNT_XVCM": 10, "AMOUNT_MEA": 42}), json!({})),
        Value::Number(10.0)
    );
    assert_eq!(
        eval_with_data(
            "MAX(AMOUNT_XVCM, AMOUNT_MEA)",
            json!({"AMOUNT_XVCM": null, "AMOUNT_MEA": 42}),
            json!({})
        ),
        Value::Number(42.0)
    );
    assert_eq!(
        eval_with_data(
            "IF(IND.TIMECALC.REFCODE == \"MAX\", MAX(AMOUNT_XVCM, AMOUNT_MEA), AMOUNT_MEA)",
            json!({
                "IND.TIMECALC.REFCODE": "MAX",
                "AMOUNT_XVCM": 10,
                "AMOUNT_MEA": 42
            }),
            json!({})
        ),
        Value::Number(42.0)
    );
}

#[test]
fn search_is_case_insensitive_and_returns_one_based_position() {
    let result = eval_with_data("SEARCH(\"security\", COMMENTS)", json!({"COMMENTS": "SeCurITY risk"}), json!({}));
    assert_eq!(result, Value::Number(1.0));
}

#[test]
fn search_returns_blank_when_substring_not_found() {
    let result = eval_with_data("SEARCH(\"danger\", COMMENTS)", json!({"COMMENTS": "all good"}), json!({}));
    assert_eq!(result, Value::Null);
}

#[test]
fn search_respects_optional_start_index() {
    let result = eval_with_data("SEARCH(\"ana\", \"bananas\", 3)", json!({}), json!({}));
    assert_eq!(result, Value::Number(4.0));
}

#[test]
fn json_resolver_lookup_scans_foreign_records() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM1".to_string(),
        vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 42}),
        ],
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
fn json_resolver_lookup_allows_unquoted_form_id() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM1".to_string(),
        vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 42}),
        ],
    );
    let result = eval_with_foreign_data(
        "LOOKUP(FORM1, DISAG_ADMIN2.REFCODE == @DISAG_ADMIN2.REFCODE, AMOUNT_TGI * 2)",
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        foreign,
    );
    assert_eq!(result, Value::Number(84.0));
}

#[test]
fn json_resolver_aggregate_scans_foreign_records() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 5}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 50}),
        ],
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
fn json_resolver_aggregate_allows_unquoted_function_and_form_id() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 5}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 50}),
        ],
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(SUM, FORM2, DISAG_ADMIN2.REFCODE == @DISAG_ADMIN2.REFCODE, AMOUNT_TGI * 2)",
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        json!({"DISAG_ADMIN2.REFCODE": "FR1.3"}),
        foreign,
    );
    assert_eq!(result, Value::Number(30.0));
}

#[test]
fn json_resolver_supports_form_ref_aliases() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM1-ID".to_string(),
        vec![
            json!({"DISAG_ADMIN2.REFCODE": "FR1.2", "AMOUNT_TGI": 10}),
            json!({"DISAG_ADMIN2.REFCODE": "FR1.3", "AMOUNT_TGI": 42}),
        ],
    );
    let mut form_ref_to_id = AHashMap::new();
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
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM1".to_string(),
        vec![json!({"AMOUNT_TGI": 10}), json!({"AMOUNT_TGI": 42})],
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
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![
            json!({"AMOUNT_TGI": 10}),
            json!({"AMOUNT_TGI": 5}),
            json!({"AMOUNT_TGI": 50}),
        ],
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
fn aggregate_sum_returns_blank_when_no_matching_records() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![json!({"KEY": "A", "AMOUNT_TGI": 10})],
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(SUM, FORM2, KEY == \"NO_MATCH\", AMOUNT_TGI)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Null);
}

#[test]
fn aggregate_sum_returns_blank_when_all_values_blank() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![
            json!({"KEY": "A", "AMOUNT_TGI": null}),
            json!({"KEY": "A", "AMOUNT_TGI": ""}),
        ],
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(SUM, FORM2, KEY == \"A\", AMOUNT_TGI)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Null);
}

#[test]
fn aggregate_sum_ignores_blank_values_when_non_blank_exists() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "FORM2".to_string(),
        vec![
            json!({"KEY": "A", "AMOUNT_TGI": null}),
            json!({"KEY": "A", "AMOUNT_TGI": ""}),
            json!({"KEY": "A", "AMOUNT_TGI": 3}),
        ],
    );
    let result = eval_with_foreign_data(
        "AGGREGATE(SUM, FORM2, KEY == \"A\", AMOUNT_TGI)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Number(3.0));
}

#[test]
fn mosaic_reduces_nested_groups_from_worked_example() {
    let rows = vec![
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"North","Period":"Jan","AMOUNT_REA":82}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"North","Period":"Jan","AMOUNT_REA":43}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"North","Period":"Jan","AMOUNT_REA":92}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"East","Period":"Jan","AMOUNT_REA":70}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"East","Period":"Jan","AMOUNT_REA":88}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"East","Period":"Jan","AMOUNT_REA":11}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"South","Period":"Jan","AMOUNT_REA":28}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"South","Period":"Jan","AMOUNT_REA":34}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"South","Period":"Jan","AMOUNT_REA":83}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"North","Period":"Feb","AMOUNT_REA":13}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"North","Period":"Feb","AMOUNT_REA":49}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"North","Period":"Feb","AMOUNT_REA":28}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"East","Period":"Feb","AMOUNT_REA":72}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"East","Period":"Feb","AMOUNT_REA":66}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"East","Period":"Feb","AMOUNT_REA":63}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"South","Period":"Feb","AMOUNT_REA":37}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"South","Period":"Feb","AMOUNT_REA":33}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"South","Period":"Feb","AMOUNT_REA":23}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"North","Period":"Mar","AMOUNT_REA":74}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"North","Period":"Mar","AMOUNT_REA":61}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"North","Period":"Mar","AMOUNT_REA":90}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"East","Period":"Mar","AMOUNT_REA":69}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"East","Period":"Mar","AMOUNT_REA":83}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"East","Period":"Mar","AMOUNT_REA":86}),
        json!({"CDE":"CLHEA","CDL":"CL","Admin1":"South","Period":"Mar","AMOUNT_REA":95}),
        json!({"CDE":"CLEDU","CDL":"CL","Admin1":"South","Period":"Mar","AMOUNT_REA":72}),
        json!({"CDE":"CLFSC","CDL":"CL","Admin1":"South","Period":"Mar","AMOUNT_REA":25}),
    ];
    let mut foreign = AHashMap::new();
    foreign.insert("6.2A".to_string(), rows);

    let result = eval_with_foreign_data(
        "MOSAIC(6.2A, CDL == \"CL\", AMOUNT_REA, Period, SUM, CDE, MAX, Admin1, SUM)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Number(607.0));
}

#[test]
fn mosaic_sumadj_avoids_subtotal_double_count() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "F".to_string(),
        vec![
            json!({"AREA":"A1","AMOUNT":10}),
            json!({"AREA":"A2","AMOUNT":12}),
            json!({"AREA":"A3","AMOUNT":14}),
            json!({"AREA":null,"AMOUNT":36}),
        ],
    );
    let result = eval_with_foreign_data(
        "MOSAIC(F, \"\", AMOUNT, AREA, SUMADJ)",
        json!({}),
        json!({}),
        foreign,
    );
    assert_eq!(result, Value::Number(36.0));
}

#[test]
fn mosaic_groups_by_logical_dimension_expression() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "F".to_string(),
        vec![
            json!({"ADMIN2":"N","POPTYPE.REFCODE":"REF","AMOUNT":10}),
            json!({"ADMIN2":"N","POPTYPE.REFCODE":"IDP","AMOUNT":100}),
            json!({"ADMIN2":"S","POPTYPE.REFCODE":"REF","AMOUNT":3}),
        ],
    );
    let result = eval_with_foreign_data(
        "MOSAIC(F, \"\", AMOUNT, POPTYPE.REFCODE == \"REF\", SUMADJ, ADMIN2, SUM)",
        json!({}),
        json!({}),
        foreign,
    );
    // TRUE bucket sums to 13 (10+3), FALSE bucket is 100, then SUM across ADMIN2 groups.
    assert_eq!(result, Value::Number(113.0));
}

#[test]
fn mosaic_sumcpx_uses_group_pipeline_when_metadata_present() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "POPTYPE".to_string(),
        vec![
            json!({"REFCODE":"REF","SUMCPXGROUP":"A"}),
            json!({"REFCODE":"IDP","SUMCPXGROUP":"A"}),
            json!({"REFCODE":"RET","SUMCPXGROUP":"S"}),
            json!({"REFCODE":"HST","SUMCPXGROUP":"S"}),
            json!({"REFCODE":"PBW","SUMCPXGROUP":"B"}),
            json!({"REFCODE":"VUG","SUMCPXGROUP":"B"}),
        ],
    );
    foreign.insert(
        "0.3.5".to_string(),
        vec![
            json!({"REFCODE":"S","FN":"MAX","NEXTGROUP":"A"}),
            json!({"REFCODE":"A","FN":"SUM","NEXTGROUP":"T"}),
            json!({"REFCODE":"B","FN":"SUM","NEXTGROUP":"T"}),
            json!({"REFCODE":"T","FN":"MAX","NEXTGROUP":""}),
        ],
    );
    foreign.insert(
        "F".to_string(),
        vec![
            json!({"POPTYPE.REFCODE":"REF","AMOUNT":1}),
            json!({"POPTYPE.REFCODE":"IDP","AMOUNT":2}),
            json!({"POPTYPE.REFCODE":"RET","AMOUNT":3}),
            json!({"POPTYPE.REFCODE":"HST","AMOUNT":4}),
            json!({"POPTYPE.REFCODE":"PBW","AMOUNT":5}),
            json!({"POPTYPE.REFCODE":"VUG","AMOUNT":6}),
        ],
    );
    let mut form_ref_to_id = AHashMap::new();
    form_ref_to_id.insert("POPTYPE".to_string(), "POPTYPE".to_string());
    let result = eval_with_foreign_data_and_form_refs(
        "MOSAIC(F, \"\", AMOUNT, POPTYPE, SUMCPX)",
        json!({}),
        json!({}),
        foreign,
        form_ref_to_id,
    );
    assert_eq!(result, Value::Number(11.0));
}

#[test]
fn mosaic_latest_uses_associated_group_column() {
    let mut foreign = AHashMap::new();
    foreign.insert(
        "F".to_string(),
        vec![
            json!({"site":"A","month":"Jan","score":3}),
            json!({"site":"A","month":"Mar","score":9}),
            json!({"site":"A","month":"Feb","score":4}),
            json!({"site":"B","month":"Jan","score":8}),
            json!({"site":"B","month":"Mar","score":1}),
        ],
    );
    let result = eval_with_foreign_data(
        "MOSAIC(F, \"\", score, month, LATEST, site, SUM)",
        json!({}),
        json!({}),
        foreign,
    );
    // Latest at A is 9 (Mar), latest at B is 1 (Mar), then SUM = 10.
    assert_eq!(result, Value::Number(10.0));
}

#[test]
fn formula_cache_reuses_compiled_instances() {
    let cache = FormulaCache::default();
    let first = cache.get_or_compile("1+1").expect("first compile");
    let second = cache.get_or_compile("1+1").expect("cached compile");
    assert!(Arc::ptr_eq(&first, &second));
}
