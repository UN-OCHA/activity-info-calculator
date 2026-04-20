//! Criterion benchmarks for formula parse, eval, and cache behavior.

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use serde_json::json;

use aic_core::formulas::{compile_formula, evaluate_compiled, JsonResolver, Value};

fn parse_only(c: &mut Criterion) {
    let formula = "IF(person.age > 18 && person.score >= 90, CONCAT(person.name, \"_ok\"), \"no\")";
    c.bench_function("formulas_parse_only", |b| {
        b.iter(|| {
            let _ = compile_formula(black_box(formula)).expect("compile");
        })
    });
}

fn eval_only_compiled(c: &mut Criterion) {
    let formula = compile_formula("person.age + person.score * 2").expect("compile");
    let data = json!({"person": {"age": 41, "score": 20}});
    c.bench_function("formulas_eval_only_compiled", |b| {
        b.iter(|| {
            let resolver = JsonResolver::new(black_box(&data), None);
            let _ = evaluate_compiled(black_box(&formula), &resolver).expect("eval");
        })
    });
}

fn end_to_end(c: &mut Criterion) {
    let formula = "person.age + person.score * 2";
    let data = json!({"person": {"age": 41, "score": 20}});
    c.bench_function("formulas_end_to_end", |b| {
        b.iter(|| {
            let compiled = compile_formula(black_box(formula)).expect("compile");
            let resolver = JsonResolver::new(black_box(&data), None);
            let _ = evaluate_compiled(&compiled, &resolver).expect("eval");
        })
    });
}

fn nested_depth(c: &mut Criterion) {
    let formula = compile_formula("a.b.c.d.e.f.g.h.i.j + 1").expect("compile");
    let data = json!({
        "a": {"b": {"c": {"d": {"e": {"f": {"g": {"h": {"i": {"j": 9}}}}}}}}}
    });
    c.bench_function("formulas_nested_depth", |b| {
        b.iter(|| {
            let resolver = JsonResolver::new(black_box(&data), None);
            let _ = evaluate_compiled(black_box(&formula), &resolver).expect("eval");
        })
    });
}

fn many_record_throughput(c: &mut Criterion) {
    let formula = compile_formula("person.a + person.b + person.c + person.d").expect("compile");
    let records: Vec<_> = (0..10_000)
        .map(|i| json!({"person": {"a": i, "b": i + 1, "c": i + 2, "d": i + 3}}))
        .collect();

    c.bench_function("formulas_many_record_throughput", |b| {
        b.iter(|| {
            let mut acc = 0.0;
            for record in &records {
                let resolver = JsonResolver::new(record, None);
                let value = evaluate_compiled(&formula, &resolver).expect("eval");
                if let Value::Number(v) = value {
                    acc += v;
                }
            }
            black_box(acc);
        })
    });
}

criterion_group!(
    formulas,
    parse_only,
    eval_only_compiled,
    end_to_end,
    nested_depth,
    many_record_throughput
);
criterion_main!(formulas);
