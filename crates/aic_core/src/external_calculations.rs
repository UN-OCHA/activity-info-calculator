//! Pipeline that loads external-calculation config from ActivityInfo form `0.3.4`, evaluates
//! filter and formula expressions, and writes back only changed `*_ECALC` fields.
//!
//! Data access goes through [`ActivityInfoTransport`] so the same logic runs on the CLI
//! (`reqwest`) and on Cloudflare Workers (`fetch`).

use crate::activityinfo::ActivityInfoTransport;
use crate::utils;
use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsColumn, QueryRowsFilterSet, QueryRowsRequest, QueryRowsRowSource,
    RecordUpdateDto, UpdateFormRecordsDto,
};
use crate::formulas::{
    evaluate_compiled, value_to_json, CompiledExpr, CompiledExpression, FormulaCache, JsonResolver,
    Value,
};
use anyhow::{Context, Result};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::PartialEq;
use std::collections::{HashMap, HashSet};
use futures::future::try_join_all;
use std::sync::Arc;
use std::time::Instant;

const CALCULATION_FORMULAS_FORM_PREFIX: &str = "0.3.4";
const USE_QUERY_ROWS_FETCH: bool = true;

/* ---------- Models ---------- */

#[derive(Debug, Serialize, Deserialize, PartialEq)]
enum CalculationFormulaKind {
    Internal,
    External,
}

#[derive(Debug, Serialize, Deserialize)]
struct CalculationFormulaRecord {
    #[serde(
        rename = "EXTCALCORDER",
        deserialize_with = "utils::from_str_to_optional_usize"
    )]
    order: Option<usize>,
    #[serde(
        rename = "EXTREPEAT",
        deserialize_with = "utils::from_str_or_num_to_usize_default_one"
    )]
    repeat: usize,
    #[serde(rename = "APPLY")]
    kind: CalculationFormulaKind,
    #[serde(rename = "FILTER")]
    filter: String,
    #[serde(rename = "FORMULA")]
    formula: String,
    #[serde(rename = "METRIC.REFCODE")]
    field_code: String,
    #[serde(rename = "DFORM.SYSNAME")]
    form_label: String,
}

struct FormulaExecutionContext<'a> {
    form_label: &'a str,
    form_id: &'a str,
    formula_record: &'a CalculationFormulaRecord,
    repeat_idx: usize,
}

struct FormulaExecutionPlan<'a> {
    formula_record: &'a CalculationFormulaRecord,
    filter: Arc<CompiledExpression>,
    formula: Arc<CompiledExpression>,
    form_ref_to_id: HashMap<String, String>,
    target_required_columns: HashSet<String>,
    foreign_required_columns: HashMap<String, HashSet<String>>,
    foreign_filter_sets: HashMap<String, Vec<QueryRowsFilterSet>>,
}

#[derive(Default)]
struct FetchCounters {
    query_rows_calls: usize,
    fallback_get_form_calls: usize,
}

/* ---------- Runner Struct ---------- */

/// Runs external calculation rows for a single ActivityInfo database.
///
/// Construct with [`ExternalCalculationRunner::new`], then call [`ExternalCalculationRunner::run`].
/// The database id is fixed for the lifetime of this value; the transport is shared if you run
/// multiple databases in sequence.
pub struct ExternalCalculationRunner {
    /// Cached database tree (forms, ids, labels) for path resolution and schema lookups.
    db_tree: DatabaseTree,
    /// ActivityInfo HTTP transport (native `reqwest`, Worker `fetch`, …).
    transport: Arc<dyn ActivityInfoTransport>,
    /// Caches compiled formulas to avoid recompiling repeated expressions.
    formula_cache: FormulaCache,
}

impl ExternalCalculationRunner {
    /// Fetches and caches the database tree for `db_id`, preparing the runner for [`run`](Self::run).
    ///
    /// Fails if the tree cannot be loaded from ActivityInfo.
    pub async fn new(db_id: &str, transport: Arc<dyn ActivityInfoTransport>) -> Result<Self> {
        let db_tree = transport
            .get_database_tree(db_id)
            .await
            .context("could not get database tree")?;
        Ok(Self {
            transport,
            db_tree,
            formula_cache: FormulaCache::default(),
        })
    }

    /// Executes all external calculation rows for this database: grouped by target form, in
    /// configured repeat passes, with optional early stop when a repeat produces no updates.
    pub async fn run(&mut self) -> Result<()> {
        let records = self.get_calculation_formula_records().await?;
        tracing::info!("retrieved {} calculation formula records", records.len());

        let external_records = self.get_sorted_external_records(&records);

        tracing::info!(
            "will process {} external calculations",
            external_records.len()
        );

        for (form_label, form_records) in self.group_records_by_form(external_records) {
            self.process_form_records(form_label.as_str(), form_records.as_slice())
                .await?;
        }

        Ok(())
    }

    /// Filters to `APPLY = External` and sorts by `EXTCALCORDER`.
    fn get_sorted_external_records<'a>(
        &self,
        records: &'a [CalculationFormulaRecord],
    ) -> Vec<&'a CalculationFormulaRecord> {
        records
            .iter()
            .filter(|r| r.kind == CalculationFormulaKind::External)
            .sorted_by(|a, b| a.order.cmp(&b.order))
            .collect()
    }

    /// Groups formula records by target form label, preserving first-seen form order.
    fn group_records_by_form<'a>(
        &self,
        records: Vec<&'a CalculationFormulaRecord>,
    ) -> Vec<(String, Vec<&'a CalculationFormulaRecord>)> {
        let mut records_by_form: HashMap<String, Vec<&CalculationFormulaRecord>> = HashMap::new();
        let mut form_order = Vec::new();

        for record in records {
            if !records_by_form.contains_key(record.form_label.as_str()) {
                form_order.push(record.form_label.clone());
            }
            records_by_form
                .entry(record.form_label.clone())
                .or_default()
                .push(record);
        }

        form_order
            .into_iter()
            .filter_map(|form_label| {
                records_by_form
                    .remove(form_label.as_str())
                    .map(|form_records| (form_label, form_records))
            })
            .collect()
    }

    /// Reads form `0.3.4` records and deserializes them into [`CalculationFormulaRecord`].
    async fn get_calculation_formula_records(&self) -> Result<Vec<CalculationFormulaRecord>> {
        let calculation_formulas_form = self
            .db_tree
            .resources
            .iter()
            .find(|&res| res.label.starts_with(CALCULATION_FORMULAS_FORM_PREFIX))
            .expect("could not find form 0.3.4 in the database tree");
        let records_raw = self
            .transport
            .get_form_records(calculation_formulas_form.id.as_str())
            .await
            .context("could not retrieve calculation formula records")?;
        let records: Vec<CalculationFormulaRecord> = records_raw
            .into_iter()
            .map(|record| serde_json::from_value(record))
            .collect::<Result<Vec<_>, _>>()
            .context("failed to deserialize calculation formula records")?;
        Ok(records)
    }

    /// Runs every external formula targeting one form: preload foreign rows, then for each repeat
    /// index fetch target rows, evaluate filter/formula, and [`apply_updates`](Self::apply_updates).
    async fn process_form_records(
        &self,
        form_label: &str,
        formulas: &[&CalculationFormulaRecord],
    ) -> Result<()> {
        let form = self
            .db_tree
            .resources
            .iter()
            .find(|&res| res.label == form_label)
            .with_context(|| format!("could not find cached form for {}", form_label))?;

        let plans = self
            .build_formula_execution_plans(formulas)
            .context("failed to build formula execution plans")?;
        let max_repeat = plans
            .iter()
            .map(|plan| plan.formula_record.repeat)
            .max()
            .unwrap_or(0);
        let all_foreign_form_ids = plans
            .iter()
            .flat_map(|plan| plan.foreign_required_columns.keys().cloned())
            .filter(|form_id| form_id.as_str() != form.id.as_str())
            .collect::<HashSet<_>>();
        let foreign_filter_sets = self.merge_safe_foreign_filter_sets(&plans);
        let mut fetch_counters = FetchCounters::default();
        let preload_start = Instant::now();
        let foreign_cache = self
            .fetch_foreign_records(
                &all_foreign_form_ids,
                &plans,
                &foreign_filter_sets,
                &mut fetch_counters,
            )
            .await
            .context("failed to preload foreign form records for formula evaluation")?;
        tracing::debug!(
            "preloaded {} foreign forms for {} in {} us",
            foreign_cache.len(),
            form_label,
            preload_start.elapsed().as_micros()
        );

        for repeat_idx in 0..max_repeat {
            let repeat_start = Instant::now();
            let fetch_start = Instant::now();
            let target_required_columns = plans
                .iter()
                .filter(|plan| repeat_idx < plan.formula_record.repeat)
                .flat_map(|plan| plan.target_required_columns.iter().cloned())
                .collect::<HashSet<_>>();
            let records = self
                .fetch_form_records(
                    form.id.as_str(),
                    &target_required_columns,
                    &mut fetch_counters,
                )
                .await
                .context("failed to fetch target form records for evaluation pass")?;
            let fetch_us = fetch_start.elapsed().as_micros();
            let lookup_memo = RefCell::new(HashMap::<String, Value>::new());
            let aggregate_memo = RefCell::new(HashMap::<String, Value>::new());
            let mut eval_us = 0_u128;
            let mut update_us = 0_u128;
            let mut formulas_run = 0_usize;
            let mut repeat_updates_count = 0_usize;
            for plan in &plans {
                if repeat_idx >= plan.formula_record.repeat {
                    continue;
                }
                formulas_run += 1;
                let exec_ctx = FormulaExecutionContext {
                    form_label,
                    form_id: form.id.as_str(),
                    formula_record: plan.formula_record,
                    repeat_idx,
                };
                let required_foreign_ids = plan
                    .form_ref_to_id
                    .values()
                    .cloned()
                    .collect::<HashSet<_>>();

                let mut foreign_records = HashMap::new();
                for foreign_form_id in &required_foreign_ids {
                    if foreign_form_id == form.id.as_str() {
                        foreign_records.insert(foreign_form_id.clone(), records.clone());
                    } else if let Some(cached) = foreign_cache.get(foreign_form_id) {
                        foreign_records.insert(foreign_form_id.clone(), cached.clone());
                    }
                }
                let eval_start = Instant::now();
                let updates = self.build_updates(
                    &exec_ctx,
                    &records,
                    plan.filter.as_ref(),
                    plan.formula.as_ref(),
                    &foreign_records,
                    &plan.form_ref_to_id,
                    &lookup_memo,
                    &aggregate_memo,
                )?;
                repeat_updates_count += updates.len();
                eval_us += eval_start.elapsed().as_micros();
                let update_start = Instant::now();
                self.apply_updates(&exec_ctx, updates).await?;
                update_us += update_start.elapsed().as_micros();
            }
            tracing::debug!(
                "repeat {}/{} for {}: records={}, formulas={}, updates={}, fetch_us={}, eval_us={}, update_us={}, total_us={}, lookup_memo_entries={}, aggregate_memo_entries={}, query_rows_calls={}, fallback_get_form_calls={}",
                repeat_idx + 1,
                max_repeat,
                form_label,
                records.len(),
                formulas_run,
                repeat_updates_count,
                fetch_us,
                eval_us,
                update_us,
                repeat_start.elapsed().as_micros(),
                lookup_memo.borrow().len(),
                aggregate_memo.borrow().len(),
                fetch_counters.query_rows_calls,
                fetch_counters.fallback_get_form_calls
            );

            if repeat_updates_count == 0 && repeat_idx + 1 < max_repeat {
                tracing::info!(
                    "stopping early for {} after repeat {}/{}: no updates in full pass",
                    form_label,
                    repeat_idx + 1,
                    max_repeat
                );
                break;
            }
        }

        Ok(())
    }

    /// Builds [`RecordUpdateDto`] values for one formula pass; skips records where the computed
    /// `*_ECALC` value equals the current field.
    fn build_updates(
        &self,
        exec_ctx: &FormulaExecutionContext,
        records: &Arc<Vec<serde_json::Value>>,
        filter: &CompiledExpression,
        formula: &CompiledExpression,
        foreign_records: &HashMap<String, Arc<Vec<serde_json::Value>>>,
        form_ref_to_id: &HashMap<String, String>,
        lookup_memo: &RefCell<HashMap<String, Value>>,
        aggregate_memo: &RefCell<HashMap<String, Value>>,
    ) -> Result<Vec<RecordUpdateDto>> {
        let target = format!("{}_ECALC", exec_ctx.formula_record.field_code);
        let mut updates_by_record: HashMap<String, HashMap<String, serde_json::Value>> =
            HashMap::new();

        for record_json in records.iter() {
            let resolver = JsonResolver::new_with_context_and_memo(
                record_json,
                None,
                Some(foreign_records),
                Some(form_ref_to_id),
                Some(lookup_memo),
                Some(aggregate_memo),
            );
            let should_apply =
                evaluate_compiled(filter, &resolver).context("failed to evaluate filter")?;

            if !should_apply.is_truthy() {
                continue;
            }

            let result =
                evaluate_compiled(formula, &resolver).context("failed to evaluate formula")?;
            let result_json = value_to_json(&result);
            let current_value = record_json.get(&target).unwrap_or(&serde_json::Value::Null);
            if *current_value == result_json {
                continue;
            }

            let record_id = record_json
                .get("@id")
                .and_then(|v| v.as_str())
                .context("record missing @id")?
                .to_string();

            updates_by_record
                .entry(record_id)
                .or_default()
                .insert(target.clone(), result_json);
        }

        Ok(updates_by_record
            .into_iter()
            .map(|(record_id, fields)| {
                RecordUpdateDto::new(exec_ctx.form_id.to_string(), record_id, fields)
            })
            .collect())
    }

    /// Compiles filter and formula strings and derives column / foreign-form requirements per row.
    fn build_formula_execution_plans<'a>(
        &self,
        formulas: &'a [&CalculationFormulaRecord],
    ) -> Result<Vec<FormulaExecutionPlan<'a>>> {
        formulas
            .iter()
            .map(|formula_record| {
                let filter = self
                    .formula_cache
                    .get_or_compile(formula_record.filter.as_str())
                    .context(format!(
                        "failed to compile filter: {}",
                        formula_record.filter
                    ))?;
                let formula = self
                    .formula_cache
                    .get_or_compile(formula_record.formula.as_str())
                    .context(format!(
                        "failed to compile formula: {}",
                        formula_record.formula
                    ))?;
                let form_ref_to_id = self
                    .collect_referenced_form_ids(filter.as_ref(), formula.as_ref())
                    .context("failed to resolve lookup/aggregate form references")?;
                let mut target_required_columns = HashSet::new();
                let mut foreign_required_columns = HashMap::new();
                self.collect_required_columns_from_expr(
                    &filter.root,
                    None,
                    &form_ref_to_id,
                    &mut target_required_columns,
                    &mut foreign_required_columns,
                )?;
                self.collect_required_columns_from_expr(
                    &formula.root,
                    None,
                    &form_ref_to_id,
                    &mut target_required_columns,
                    &mut foreign_required_columns,
                )?;
                let mut foreign_filter_sets = HashMap::new();
                self.collect_foreign_filter_sets_from_expr(
                    &filter.root,
                    &form_ref_to_id,
                    &mut foreign_filter_sets,
                )?;
                self.collect_foreign_filter_sets_from_expr(
                    &formula.root,
                    &form_ref_to_id,
                    &mut foreign_filter_sets,
                )?;
                target_required_columns.insert(format!("{}_ECALC", formula_record.field_code));
                Ok(FormulaExecutionPlan {
                    formula_record,
                    filter,
                    formula,
                    form_ref_to_id,
                    target_required_columns,
                    foreign_required_columns,
                    foreign_filter_sets,
                })
            })
            .collect()
    }

    /// Collects form ids referenced by `LOOKUP` / `AGGREGATE` in the compiled filter and formula.
    fn collect_referenced_form_ids(
        &self,
        filter: &CompiledExpression,
        formula: &CompiledExpression,
    ) -> Result<HashMap<String, String>> {
        let mut form_ref_to_id = HashMap::new();
        self.collect_form_ids_from_expr(&filter.root, &mut form_ref_to_id)?;
        self.collect_form_ids_from_expr(&formula.root, &mut form_ref_to_id)?;
        Ok(form_ref_to_id)
    }

    /// Walks an expression tree and records `LOOKUP` / `AGGREGATE` form literal arguments.
    fn collect_form_ids_from_expr(
        &self,
        expr: &CompiledExpr,
        form_ref_to_id: &mut HashMap<String, String>,
    ) -> Result<()> {
        match expr {
            CompiledExpr::Literal(_) | CompiledExpr::Variable(_) => {}
            CompiledExpr::Unary { expr, .. } => {
                self.collect_form_ids_from_expr(expr, form_ref_to_id)?
            }
            CompiledExpr::Binary { left, right, .. } => {
                self.collect_form_ids_from_expr(left, form_ref_to_id)?;
                self.collect_form_ids_from_expr(right, form_ref_to_id)?;
            }
            CompiledExpr::Function {
                upper_name, args, ..
            } => {
                if upper_name.as_ref() == "LOOKUP" {
                    if let Some(form_ref) = Self::string_literal_arg(args, 0) {
                        let form_id = self.resolve_form_reference(form_ref)?;
                        form_ref_to_id.insert(form_ref.to_string(), form_id);
                    }
                } else if upper_name.as_ref() == "AGGREGATE" {
                    if let Some(form_ref) = Self::string_literal_arg(args, 1) {
                        let form_id = self.resolve_form_reference(form_ref)?;
                        form_ref_to_id.insert(form_ref.to_string(), form_id);
                    }
                }
                for arg in args.iter() {
                    self.collect_form_ids_from_expr(arg, form_ref_to_id)?;
                }
            }
        }
        Ok(())
    }

    /// Returns the string literal at `args[idx]` when it is a string [`Value`](crate::formulas::Value).
    fn string_literal_arg(args: &[CompiledExpr], idx: usize) -> Option<&str> {
        let arg = args.get(idx)?;
        if let CompiledExpr::Literal(Value::String(value)) = arg {
            Some(value.as_str())
        } else {
            None
        }
    }

    /// Loads all foreign forms needed by `plans` in parallel (query-rows when enabled, else full form fetch).
    async fn fetch_foreign_records(
        &self,
        form_ids: &HashSet<String>,
        plans: &[FormulaExecutionPlan<'_>],
        foreign_filter_sets: &HashMap<String, Vec<QueryRowsFilterSet>>,
        counters: &mut FetchCounters,
    ) -> Result<HashMap<String, Arc<Vec<serde_json::Value>>>> {
        if form_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut required_by_form: HashMap<String, HashSet<String>> = HashMap::new();
        for plan in plans {
            for (form_id, cols) in &plan.foreign_required_columns {
                required_by_form
                    .entry(form_id.clone())
                    .or_default()
                    .extend(cols.iter().cloned());
            }
        }

        let use_query_rows = USE_QUERY_ROWS_FETCH;
        let fetch_futures = form_ids.iter().map(|form_id| {
            let transport = self.transport.clone();
            let form_id = form_id.clone();
            let required_columns = required_by_form
                .get(&form_id)
                .cloned()
                .unwrap_or_default();
            let filter_sets = foreign_filter_sets.get(&form_id).cloned();
            async move {
                if use_query_rows {
                    let request =
                        build_query_rows_request(form_id.as_str(), &required_columns, filter_sets);
                    let queried = transport.query_rows(request).await;
                    match queried {
                        Ok(rows) => {
                            let converted = convert_query_rows(rows, &required_columns);
                            match converted {
                                Ok(values) => Ok((form_id, Arc::new(values), true, false)),
                                Err(_) => {
                                    let full = transport.get_form_records(form_id.as_str()).await;
                                    full.map(|records| (form_id, Arc::new(records), false, true))
                                }
                            }
                        }
                        Err(_) => {
                            let full = transport.get_form_records(form_id.as_str()).await;
                            full.map(|records| (form_id, Arc::new(records), false, true))
                        }
                    }
                } else {
                    let full = transport.get_form_records(form_id.as_str()).await;
                    full.map(|records| (form_id, Arc::new(records), false, false))
                }
            }
        });

        let joined = try_join_all(fetch_futures)
            .await
            .context("could not retrieve foreign form records from parallel fetch")?;

        let mut foreign_records = HashMap::new();
        for (form_id, records, used_query_rows, used_fallback) in joined {
            if used_query_rows {
                counters.query_rows_calls += 1;
            }
            if used_fallback {
                counters.fallback_get_form_calls += 1;
            }
            foreign_records.insert(form_id, records);
        }
        Ok(foreign_records)
    }

    /// Loads target form rows, preferring query-rows for column subset when enabled.
    async fn fetch_form_records(
        &self,
        form_id: &str,
        required_columns: &HashSet<String>,
        counters: &mut FetchCounters,
    ) -> Result<Arc<Vec<serde_json::Value>>> {
        if USE_QUERY_ROWS_FETCH {
            let request = build_query_rows_request(form_id, required_columns, None);
            let queried = self.transport.query_rows(request).await;
            match queried {
                Ok(rows) => {
                    counters.query_rows_calls += 1;
                    match convert_query_rows(rows, required_columns) {
                        Ok(converted) => return Ok(Arc::new(converted)),
                        Err(err) => {
                            counters.fallback_get_form_calls += 1;
                            tracing::warn!(
                                "query_rows conversion failed for {} ({}), falling back to get_form_get",
                                form_id,
                                err
                            );
                        }
                    }
                }
                Err(err) => {
                    counters.fallback_get_form_calls += 1;
                    tracing::warn!(
                        "query_rows_post failed for {} ({:?}), falling back to get_form_get",
                        form_id,
                        err
                    );
                }
            }
        }

        let records = self
            .transport
            .get_form_records(form_id)
            .await
            .with_context(|| format!("could not retrieve form records for {}", form_id))?;
        Ok(Arc::new(records))
    }

    /// Resolves a form reference to an id: accepts a raw id, or a unique label prefix in the tree.
    fn resolve_form_reference(&self, form_ref: &str) -> Result<String> {
        if self
            .db_tree
            .resources
            .iter()
            .any(|resource| resource.id == form_ref)
        {
            return Ok(form_ref.to_string());
        }

        let matches = self
            .db_tree
            .resources
            .iter()
            .filter(|resource| resource.label.starts_with(form_ref))
            .collect::<Vec<_>>();

        match matches.as_slice() {
            [single] => Ok(single.id.clone()),
            [] => Err(anyhow::anyhow!(
                "form reference '{}' did not match any form id or label prefix",
                form_ref
            )),
            _ => {
                let candidates = matches
                    .iter()
                    .map(|resource| format!("{} ({})", resource.label, resource.id))
                    .join(", ");
                Err(anyhow::anyhow!(
                    "form reference '{}' is ambiguous; matches: {}",
                    form_ref,
                    candidates
                ))
            }
        }
    }

    /// Collects dotted column paths referenced by variables (originating vs foreign) for query-rows.
    fn collect_required_columns_from_expr(
        &self,
        expr: &CompiledExpr,
        current_foreign_form: Option<&str>,
        form_ref_to_id: &HashMap<String, String>,
        target_columns: &mut HashSet<String>,
        foreign_columns: &mut HashMap<String, HashSet<String>>,
    ) -> Result<()> {
        match expr {
            CompiledExpr::Literal(_) => {}
            CompiledExpr::Variable(path) => {
                let dotted = path.segments.join(".");
                if path.originating {
                    target_columns.insert(dotted);
                } else if let Some(form_id) = current_foreign_form {
                    foreign_columns
                        .entry(form_id.to_string())
                        .or_default()
                        .insert(dotted);
                } else {
                    target_columns.insert(dotted);
                }
            }
            CompiledExpr::Unary { expr, .. } => self.collect_required_columns_from_expr(
                expr,
                current_foreign_form,
                form_ref_to_id,
                target_columns,
                foreign_columns,
            )?,
            CompiledExpr::Binary { left, right, .. } => {
                self.collect_required_columns_from_expr(
                    left,
                    current_foreign_form,
                    form_ref_to_id,
                    target_columns,
                    foreign_columns,
                )?;
                self.collect_required_columns_from_expr(
                    right,
                    current_foreign_form,
                    form_ref_to_id,
                    target_columns,
                    foreign_columns,
                )?;
            }
            CompiledExpr::Function {
                upper_name, args, ..
            } => {
                if upper_name.as_ref() == "LOOKUP" {
                    if let Some(form_ref) = Self::string_literal_arg(args, 0) {
                        let form_id = form_ref_to_id.get(form_ref).with_context(|| {
                            format!("missing resolved form id for '{}'", form_ref)
                        })?;
                        if let Some(criteria) = args.get(1) {
                            self.collect_required_columns_from_expr(
                                criteria,
                                Some(form_id),
                                form_ref_to_id,
                                target_columns,
                                foreign_columns,
                            )?;
                        }
                        if let Some(expression) = args.get(2) {
                            self.collect_required_columns_from_expr(
                                expression,
                                Some(form_id),
                                form_ref_to_id,
                                target_columns,
                                foreign_columns,
                            )?;
                        }
                    }
                } else if upper_name.as_ref() == "AGGREGATE" {
                    if let Some(form_ref) = Self::string_literal_arg(args, 1) {
                        let form_id = form_ref_to_id.get(form_ref).with_context(|| {
                            format!("missing resolved form id for '{}'", form_ref)
                        })?;
                        if let Some(criteria) = args.get(2) {
                            self.collect_required_columns_from_expr(
                                criteria,
                                Some(form_id),
                                form_ref_to_id,
                                target_columns,
                                foreign_columns,
                            )?;
                        }
                        if let Some(expression) = args.get(3) {
                            self.collect_required_columns_from_expr(
                                expression,
                                Some(form_id),
                                form_ref_to_id,
                                target_columns,
                                foreign_columns,
                            )?;
                        }
                    }
                } else {
                    for arg in args.iter() {
                        self.collect_required_columns_from_expr(
                            arg,
                            current_foreign_form,
                            form_ref_to_id,
                            target_columns,
                            foreign_columns,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Extracts simple equality filter sets from `LOOKUP` / `AGGREGATE` criteria for query-rows.
    fn collect_foreign_filter_sets_from_expr(
        &self,
        expr: &CompiledExpr,
        form_ref_to_id: &HashMap<String, String>,
        foreign_filter_sets: &mut HashMap<String, Vec<QueryRowsFilterSet>>,
    ) -> Result<()> {
        match expr {
            CompiledExpr::Literal(_) | CompiledExpr::Variable(_) => {}
            CompiledExpr::Unary { expr, .. } => self.collect_foreign_filter_sets_from_expr(
                expr,
                form_ref_to_id,
                foreign_filter_sets,
            )?,
            CompiledExpr::Binary { left, right, .. } => {
                self.collect_foreign_filter_sets_from_expr(
                    left,
                    form_ref_to_id,
                    foreign_filter_sets,
                )?;
                self.collect_foreign_filter_sets_from_expr(
                    right,
                    form_ref_to_id,
                    foreign_filter_sets,
                )?;
            }
            CompiledExpr::Function {
                upper_name, args, ..
            } => {
                let foreign_form_id = if upper_name.as_ref() == "LOOKUP" {
                    Self::string_literal_arg(args, 0)
                        .and_then(|form_ref| form_ref_to_id.get(form_ref))
                        .cloned()
                } else if upper_name.as_ref() == "AGGREGATE" {
                    Self::string_literal_arg(args, 1)
                        .and_then(|form_ref| form_ref_to_id.get(form_ref))
                        .cloned()
                } else {
                    None
                };

                if let Some(form_id) = foreign_form_id {
                    let criteria_idx = if upper_name.as_ref() == "LOOKUP" {
                        1
                    } else {
                        2
                    };
                    if let Some(criteria_expr) = args.get(criteria_idx) {
                        let filter_sets = Self::extract_filter_sets_from_criteria(criteria_expr);
                        if !filter_sets.is_empty() {
                            foreign_filter_sets
                                .entry(form_id)
                                .or_default()
                                .extend(filter_sets);
                        }
                    }
                }

                for arg in args.iter() {
                    self.collect_foreign_filter_sets_from_expr(
                        arg,
                        form_ref_to_id,
                        foreign_filter_sets,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Merges filter sets per foreign form only when a single formula contributed (conservative).
    fn merge_safe_foreign_filter_sets(
        &self,
        plans: &[FormulaExecutionPlan<'_>],
    ) -> HashMap<String, Vec<QueryRowsFilterSet>> {
        let mut by_form: HashMap<String, Vec<Vec<QueryRowsFilterSet>>> = HashMap::new();
        for plan in plans {
            for (form_id, sets) in &plan.foreign_filter_sets {
                by_form
                    .entry(form_id.clone())
                    .or_default()
                    .push(sets.clone());
            }
        }

        let mut merged = HashMap::new();
        for (form_id, set_groups) in by_form {
            // Conservative guardrail: only apply when exactly one plan contributes sets
            // for this foreign form, avoiding accidental over-restriction across formulas.
            if set_groups.len() == 1 {
                merged.insert(form_id, set_groups.into_iter().next().unwrap_or_default());
            }
        }
        merged
    }

    /// Turns a criteria expression into `QueryRowsFilterSet` entries when it is a conjunction of simple equalities.
    fn extract_filter_sets_from_criteria(criteria: &CompiledExpr) -> Vec<QueryRowsFilterSet> {
        fn gather(expr: &CompiledExpr, out: &mut Vec<QueryRowsFilterSet>) -> bool {
            match expr {
                CompiledExpr::Binary { left, op, right } => match op {
                    crate::formulas::BinaryOp::And => gather(left, out) && gather(right, out),
                    crate::formulas::BinaryOp::Eq => {
                        let (var_side, lit_side) = match (left.as_ref(), right.as_ref()) {
                            (CompiledExpr::Variable(path), CompiledExpr::Literal(v))
                                if !path.originating =>
                            {
                                (path.segments.join("."), Some(v))
                            }
                            (CompiledExpr::Literal(v), CompiledExpr::Variable(path))
                                if !path.originating =>
                            {
                                (path.segments.join("."), Some(v))
                            }
                            _ => (String::new(), None),
                        };
                        if let Some(lit) = lit_side {
                            if var_side.is_empty() {
                                return false;
                            }
                            if let Some(value) = literal_to_filter_value(lit) {
                                out.push(QueryRowsFilterSet::new(var_side, vec![value]));
                                return true;
                            }
                        }
                        false
                    }
                    _ => false,
                },
                CompiledExpr::Literal(Value::Bool(true)) => true,
                CompiledExpr::Literal(Value::String(s)) if s.trim().is_empty() => true,
                _ => false,
            }
        }

        let mut filter_sets = Vec::new();
        if gather(criteria, &mut filter_sets) {
            filter_sets
        } else {
            Vec::new()
        }
    }

    /// POSTs non-empty update batches to ActivityInfo and logs progress for the current repeat.
    async fn apply_updates(
        &self,
        exec_ctx: &FormulaExecutionContext<'_>,
        updates: Vec<RecordUpdateDto>,
    ) -> Result<()> {
        let updates_count = updates.len();
        if updates_count == 0 {
            return Ok(());
        }

        tracing::debug!(
            "applying {} updates to form {} (formula {}, repeat {}/{})",
            updates_count,
            exec_ctx.form_label,
            exec_ctx.formula_record.field_code,
            exec_ctx.repeat_idx + 1,
            exec_ctx.formula_record.repeat
        );

        let update_result = self
            .transport
            .update_form_records(UpdateFormRecordsDto { changes: updates })
            .await;
        if let Err(err) = update_result {
            tracing::error!("update form records failed: {err:?}");
            return Err(err).context("failed to update form records");
        }

        tracing::info!(
            "updated {} form records in form {} (formula {}, repeat {}/{})",
            updates_count,
            exec_ctx.form_label,
            exec_ctx.formula_record.field_code,
            exec_ctx.repeat_idx + 1,
            exec_ctx.formula_record.repeat
        );

        Ok(())
    }
}

/// Builds a [`QueryRowsRequest`] for the given form id, optional filter sets, and required columns.
fn build_query_rows_request(
    form_id: &str,
    required_columns: &HashSet<String>,
    filter_sets: Option<Vec<QueryRowsFilterSet>>,
) -> QueryRowsRequest {
    let mut columns = Vec::with_capacity(required_columns.len() + 1);
    let mut id_column = QueryRowsColumn::new("@id".to_string());
    id_column.expression = Some("_id".to_string());
    columns.push(id_column);
    for column_name in required_columns.iter().sorted() {
        let mut column = QueryRowsColumn::new(column_name.clone());
        column.expression = Some(column_name.clone());
        columns.push(column);
    }

    let mut request = QueryRowsRequest::new(columns);
    request.row_sources = Some(vec![QueryRowsRowSource::new(form_id.to_string())]);
    request.filter_sets = filter_sets;
    request
}

/// Converts query-rows maps into the same JSON object shape used by full form fetches (`@id` + columns).
fn convert_query_rows(
    rows: Vec<HashMap<String, serde_json::Value>>,
    required_columns: &HashSet<String>,
) -> Result<Vec<serde_json::Value>> {
    let mut converted = Vec::with_capacity(rows.len());
    for row in rows {
        let mut map = serde_json::Map::new();
        let id = row
            .get("@id")
            .cloned()
            .context("query_rows row missing @id column")?;
        map.insert("@id".to_string(), id);
        for key in required_columns {
            map.insert(
                key.clone(),
                row.get(key).cloned().unwrap_or(serde_json::Value::Null),
            );
        }
        converted.push(serde_json::Value::Object(map));
    }
    Ok(converted)
}

/// Maps a formula [`Value`](crate::formulas::Value) to a string suitable for a query-rows filter.
fn literal_to_filter_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(v) => Some(v.clone()),
        Value::Number(v) => Some(v.to_string()),
        Value::Bool(v) => Some(v.to_string()),
    }
}
