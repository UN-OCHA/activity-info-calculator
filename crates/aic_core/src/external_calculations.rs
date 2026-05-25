//! Pipeline that loads external-calculation config from ActivityInfo form `0.3.4`, evaluates
//! filter and formula expressions, and writes back only changed `*_ECALC` fields.
//!
//! Data access goes through [`ActivityInfoTransport`] so the same logic runs on the CLI
//! (`reqwest`) and on Cloudflare Workers (`fetch`).

use crate::activityinfo::{ActivityInfoTransport, UpdateFormRecordsOutcome};
use crate::formulas::{
    evaluate_compiled, value_to_json, AggregateKey, CompiledExpr, CompiledExpression, FormulaCache,
    JsonResolver, LookupKey, PrefilterKey, Value,
};
use crate::utils;
use ahash::{AHashMap, AHashSet};
use anyhow::{anyhow, Context, Result};
use futures::future::try_join_all;
use itertools::Itertools;
use openapi_activityinfo::models::{
    Database, QueryColumn, QueryFilterSet, QueryRowsRequest, QuerySource, RecordUpdateChange,
    RecordUpdateRequest,
};
use parking_lot::RwLock;
use rayon::prelude::*;
use serde::Deserialize;
use std::cmp::PartialEq;
use std::sync::Arc;
use std::time::Instant;

const CALCULATION_FORMULAS_FORM_PREFIX: &str = "0.3.4";
const USE_QUERY_ROWS_FETCH: bool = true;

/* ---------- Models ---------- */

#[derive(Debug, Clone, Deserialize, PartialEq)]
enum CalculationFormulaKind {
    Internal,
    External,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
enum CalculationFormulaStatus {
    Active,
    Clear,
    #[serde(other)]
    Inactive,
}

#[derive(Debug, Clone, Deserialize)]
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
    #[serde(rename = "FILTER", default)]
    filter: Option<String>,
    #[serde(rename = "FORMULA")]
    formula: String,
    #[serde(rename = "METRIC.REFCODE")]
    field_code: String,
    #[serde(rename = "DFORM.SYSNAME")]
    form_label: String,
    #[serde(rename = "DESC")]
    description: String,
    #[serde(rename = "STATUS", default, skip_serializing_if = "Option::is_none")]
    status: Option<CalculationFormulaStatus>,
}

struct FormulaExecutionContext<'a> {
    form_label: &'a str,
    form_id: &'a str,
    formula_record: &'a CalculationFormulaRecord,
    repeat_idx: usize,
}

struct FormulaExecutionPlan<'a> {
    formula_record: &'a CalculationFormulaRecord,
    filter: Option<Arc<CompiledExpression>>,
    formula: Arc<CompiledExpression>,
    form_ref_to_id: AHashMap<String, String>,
    foreign_forms_requiring_rows: AHashSet<String>,
    target_required_columns: AHashSet<String>,
    foreign_required_columns: AHashMap<String, AHashSet<String>>,
    foreign_filter_sets: AHashMap<String, Vec<QueryFilterSet>>,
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
    db_tree: Database,
    /// ActivityInfo HTTP transport (native `reqwest`, Worker `fetch`, …).
    transport: Arc<dyn ActivityInfoTransport>,
    /// Caches compiled formulas to avoid recompiling repeated expressions.
    formula_cache: FormulaCache,
}

#[derive(Debug, Default, Clone)]
pub struct ExternalCalculationRunResult {
    pub enqueued_job_ids: Vec<String>,
}

/// Options for [`ExternalCalculationRunner::run`].
#[derive(Debug, Clone)]
pub struct ExternalCalculationRunOptions {
    /// Calculation order index to resume external calculations from.
    pub init_calcorder: usize,
    /// When `false` (default), inactive formula rows are excluded from syntax preflight.
    pub check_inactive_records: bool,
}

impl Default for ExternalCalculationRunOptions {
    fn default() -> Self {
        Self {
            init_calcorder: 0,
            check_inactive_records: false,
        }
    }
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
    pub async fn run(
        &mut self,
        options: ExternalCalculationRunOptions,
    ) -> Result<ExternalCalculationRunResult> {
        let records = self.get_calculation_formula_records().await?;
        tracing::info!("retrieved {} calculation formula records", records.len());
        self.validate_formula_syntax(records.as_slice(), options.check_inactive_records)?;

        let external_records =
            self.get_sorted_external_records(&records, options.init_calcorder);

        tracing::info!(
            event = "aic.calculations.plan",
            external_count = external_records.len()
        );

        let mut enqueued_job_ids = Vec::new();
        for (form_label, form_records) in self.group_records_by_form(external_records) {
            let mut form_jobs = self
                .process_form_records(form_label.as_str(), form_records.as_slice())
                .await?;
            enqueued_job_ids.append(&mut form_jobs);
        }

        Ok(ExternalCalculationRunResult { enqueued_job_ids })
    }

    fn is_inactive(record: &CalculationFormulaRecord) -> bool {
        record
            .status
            .clone()
            .or(Some(CalculationFormulaStatus::Active))
            == Some(CalculationFormulaStatus::Inactive)
    }

    /// Preflight-compiles filter/formula text for calculation records and surfaces rich errors.
    ///
    /// Inactive rows are skipped unless `check_inactive_records` is true.
    fn validate_formula_syntax(
        &self,
        records: &[CalculationFormulaRecord],
        check_inactive_records: bool,
    ) -> Result<()> {
        let mut error_count = 0usize;
        let mut validated_records = 0usize;
        let mut filter_validations = 0usize;
        let mut skipped_inactive = 0usize;
        for (_idx, record) in records.iter().enumerate() {
            if !check_inactive_records && Self::is_inactive(record) {
                skipped_inactive += 1;
                continue;
            }
            validated_records += 1;
            if let Some(filter) = record.filter.as_deref().filter(|s| !s.is_empty()) {
                filter_validations += 1;
                if let Err(err) = self.formula_cache.get_or_compile(filter) {
                    error_count += 1;
                    tracing::error!(
                        "invalid FILTER formula in {} [{}] (field {}, kind {:?}, order {:?}): `{}` -> {}",
                        record.form_label,
                        filter,
                        record.field_code,
                        record.kind,
                        record.order,
                        filter,
                        err
                    );
                }
            }

            if let Err(err) = self.formula_cache.get_or_compile(record.formula.as_str()) {
                error_count += 1;
                tracing::error!(
                    "invalid FORMULA expression in {} [{}] (field {}, kind {:?}, order {:?}): `{}` -> {}",
                    record.form_label,
                    if record.formula.is_empty() {
                        "<empty>"
                    } else {
                        record.formula.as_str()
                    },
                    record.field_code,
                    record.kind,
                    record.order,
                    record.formula,
                    err
                );
            }
        }

        if error_count > 0 {
            return Err(anyhow::anyhow!(
                "aborting run: found {} invalid formula expression(s); see error logs above",
                error_count
            ));
        }

        tracing::info!(
            "validated {} formula/filter expression(s) across {} calculation record(s){}",
            validated_records + filter_validations,
            validated_records,
            if skipped_inactive > 0 {
                format!(" (skipped {skipped_inactive} inactive record(s))")
            } else {
                String::new()
            }
        );

        Ok(())
    }

    /// Filters to `APPLY = External` and sorts by `EXTCALCORDER`.
    fn get_sorted_external_records<'a>(
        &self,
        records: &'a [CalculationFormulaRecord],
        init_calcorder: usize,
    ) -> Vec<&'a CalculationFormulaRecord> {
        records
            .iter()
            .filter(|r| {
                r.kind == CalculationFormulaKind::External
                    && r.order.is_some_and(|o| o >= init_calcorder)
                    && !Self::is_inactive(r)
            })
            .sorted_by_key(|r| r.order)
            .collect()
    }

    /// Groups formula records by target form label, preserving first-seen form order.
    fn group_records_by_form<'a>(
        &self,
        records: Vec<&'a CalculationFormulaRecord>,
    ) -> Vec<(String, Vec<&'a CalculationFormulaRecord>)> {
        let mut seen_order: Vec<String> = Vec::new();
        let mut by_form: AHashMap<String, Vec<&'a CalculationFormulaRecord>> = AHashMap::new();
        for record in records {
            let label = record.form_label.clone();
            if !by_form.contains_key(&label) {
                seen_order.push(label.clone());
            }
            by_form.entry(label).or_default().push(record);
        }
        seen_order
            .into_iter()
            .map(|label| {
                let group = by_form.remove(&label).unwrap();
                (label, group)
            })
            .collect()
    }

    /// Reads form `0.3.4` records and deserializes them into [`CalculationFormulaRecord`].
    async fn get_calculation_formula_records(&self) -> Result<Vec<CalculationFormulaRecord>> {
        let calculation_formulas_form = self
            .db_tree
            .resources
            .iter()
            .find(|&res| {
                res.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with(CALCULATION_FORMULAS_FORM_PREFIX))
            })
            .with_context(|| {
                format!(
                    "could not find form with prefix '{}' in the database tree",
                    CALCULATION_FORMULAS_FORM_PREFIX
                )
            })?;
        let records_raw = self
            .transport
            .get_form_records(calculation_formulas_form.id.as_str())
            .await
            .context("could not retrieve calculation formula records")?;
        let records: Vec<CalculationFormulaRecord> = records_raw
            .into_iter()
            .map(serde_json::from_value)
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
    ) -> Result<Vec<String>> {
        let form = self
            .db_tree
            .resources
            .iter()
            .find(|&res| res.label.as_deref() == Some(form_label))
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
            .flat_map(|plan| {
                plan.foreign_required_columns
                    .keys()
                    .cloned()
                    .chain(plan.foreign_forms_requiring_rows.iter().cloned())
            })
            .filter(|form_id| form_id.as_str() != form.id.as_str())
            .collect::<AHashSet<_>>();
        let foreign_filter_sets = self.merge_safe_foreign_filter_sets(&plans);
        let mut fetch_counters = FetchCounters::default();
        let foreign_cache = self
            .fetch_foreign_records(
                &all_foreign_form_ids,
                &plans,
                &foreign_filter_sets,
                &mut fetch_counters,
            )
            .await
            .context("failed to preload foreign form records for formula evaluation")?;
        let mut enqueued_job_ids = Vec::new();
        for repeat_idx in 0..max_repeat {
            let repeat_start = Instant::now();
            let active_plans = plans
                .iter()
                .filter(|plan| repeat_idx < plan.formula_record.repeat)
                .collect::<Vec<_>>();
            let lookup_memo = RwLock::new(AHashMap::<LookupKey, Value>::new());
            let aggregate_memo = RwLock::new(AHashMap::<AggregateKey, Value>::new());
            let aggregate_prefilter_index_memo =
                RwLock::new(AHashMap::<PrefilterKey, AHashMap<String, Vec<usize>>>::new());
            let aggregate_prefilter_conditions_memo =
                RwLock::new(AHashMap::<usize, crate::formulas::PrefilterPlan>::new());
            let mut fetch_us = 0_u128;
            let mut eval_us = 0_u128;
            let mut update_us = 0_u128;
            let mut formulas_run = 0_usize;
            let mut repeat_updates_count = 0_usize;

            // Enforce calcorder barriers: run each calcorder group only after the previous group completes.
            //
            // NOTE: We refetch the target records per group so later calcorders see updates made by
            // earlier calcorders within the same repeat pass.
            for (calcorder, group) in &active_plans
                .iter()
                .copied()
                .chunk_by(|plan| plan.formula_record.order.unwrap_or(0))
            {
                let group_plans = group.collect_vec();
                let mut group_required_columns = group_plans
                    .iter()
                    .flat_map(|plan| plan.target_required_columns.iter().cloned())
                    .collect::<AHashSet<_>>();
                for plan in &group_plans {
                    if let Some(self_foreign_columns) =
                        plan.foreign_required_columns.get(form.id.as_str())
                    {
                        group_required_columns.extend(self_foreign_columns.iter().cloned());
                    }
                }

                let fetch_start = Instant::now();
                let records = self
                    .fetch_form_records(
                        form.id.as_str(),
                        &group_required_columns,
                        &mut fetch_counters,
                    )
                    .await
                    .context("failed to fetch target form records for calcorder group")?;
                fetch_us += fetch_start.elapsed().as_micros();

                formulas_run += group_plans.len();

                let results = try_join_all(group_plans.into_iter().map(|plan| async {
                    let exec_ctx = FormulaExecutionContext {
                        form_label,
                        form_id: form.id.as_str(),
                        formula_record: plan.formula_record,
                        repeat_idx,
                    };
                    tracing::info!(
                        event = "aic.calc.start",
                        form_label = %exec_ctx.formula_record.form_label,
                        calc_description = %exec_ctx.formula_record.description,
                        field_code = %exec_ctx.formula_record.field_code,
                        calcorder = exec_ctx.formula_record.order.unwrap_or(0),
                        repeat_idx = exec_ctx.repeat_idx + 1,
                        repeat_max = exec_ctx.formula_record.repeat
                    );
                    let eval_start = Instant::now();
                    let updates = self.build_updates(
                        &exec_ctx,
                        &records,
                        plan.filter.as_deref(),
                        plan.formula.as_ref(),
                        &foreign_cache,
                        &plan.form_ref_to_id,
                        &lookup_memo,
                        &aggregate_memo,
                        &aggregate_prefilter_index_memo,
                        &aggregate_prefilter_conditions_memo,
                    )?;
                    let eval_us = eval_start.elapsed().as_micros();
                    let updates_count = updates.len();
                    let update_start = Instant::now();
                    let jobs = self.apply_updates(&exec_ctx, updates).await?;
                    let update_us = update_start.elapsed().as_micros();
                    tracing::info!(
                        event = "aic.calc.finish",
                        form_label = %exec_ctx.formula_record.form_label,
                        calc_description = %exec_ctx.formula_record.description,
                        field_code = %exec_ctx.formula_record.field_code,
                        calcorder = exec_ctx.formula_record.order.unwrap_or(0),
                        repeat_idx = exec_ctx.repeat_idx + 1,
                        repeat_max = exec_ctx.formula_record.repeat,
                        updated_records = updates_count,
                        eval_us,
                        update_us
                    );
                    Ok::<_, anyhow::Error>((updates_count, jobs, eval_us, update_us))
                }))
                .await
                .with_context(|| format!("calcorder group {calcorder} failed"))?;

                for (updates_count, mut jobs, plan_eval_us, plan_update_us) in results {
                    repeat_updates_count += updates_count;
                    eval_us += plan_eval_us;
                    update_us += plan_update_us;
                    enqueued_job_ids.append(&mut jobs);
                }
            }
            let lookup_memo_entries = lookup_memo.read().len();
            let aggregate_memo_entries = aggregate_memo.read().len();
            let aggregate_prefilter_index_entries = aggregate_prefilter_index_memo.read().len();
            let aggregate_prefilter_conditions_entries =
                aggregate_prefilter_conditions_memo.read().len();
            tracing::debug!(
                "repeat {}/{} for {}: formulas={}, updates={}, fetch_us={}, eval_us={}, update_us={}, total_us={}, lookup_memo_entries={}, aggregate_memo_entries={}, aggregate_prefilter_index_entries={}, aggregate_prefilter_conditions_entries={}, query_rows_calls={}, fallback_get_form_calls={}",
                repeat_idx + 1,
                max_repeat,
                form_label,
                formulas_run,
                repeat_updates_count,
                fetch_us,
                eval_us,
                update_us,
                repeat_start.elapsed().as_micros(),
                lookup_memo_entries,
                aggregate_memo_entries,
                aggregate_prefilter_index_entries,
                aggregate_prefilter_conditions_entries,
                fetch_counters.query_rows_calls,
                fetch_counters.fallback_get_form_calls
            );
            // Release large memo payloads before the end of the repeat scope to reduce destructor work.
            lookup_memo.write().clear();
            aggregate_memo.write().clear();
            aggregate_prefilter_index_memo.write().clear();
            aggregate_prefilter_conditions_memo.write().clear();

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

        Ok(enqueued_job_ids)
    }

    /// Builds [`RecordUpdateChange`] values for one formula pass; skips records where the computed
    /// `*_ECALC` value equals the current field.
    fn build_updates(
        &self,
        exec_ctx: &FormulaExecutionContext,
        records: &Vec<serde_json::Value>,
        filter: Option<&CompiledExpression>,
        formula: &CompiledExpression,
        foreign_records: &AHashMap<String, Vec<serde_json::Value>>,
        form_ref_to_id: &AHashMap<String, String>,
        lookup_memo: &RwLock<AHashMap<LookupKey, Value>>,
        aggregate_memo: &RwLock<AHashMap<AggregateKey, Value>>,
        aggregate_prefilter_index_memo: &RwLock<
            AHashMap<PrefilterKey, AHashMap<String, Vec<usize>>>,
        >,
        aggregate_prefilter_conditions_memo: &RwLock<
            AHashMap<usize, crate::formulas::PrefilterPlan>,
        >,
    ) -> Result<Vec<RecordUpdateChange>> {
        let target = format!("{}_ECALC", exec_ctx.formula_record.field_code);
        let form_id = exec_ctx.form_id.to_string();
        let is_clear_status = matches!(
            exec_ctx.formula_record.status,
            Some(CalculationFormulaStatus::Clear)
        );

        records
            .par_iter()
            .filter_map(|record_json| {
                let resolver = JsonResolver::new_with_context_and_memo(
                    record_json,
                    None,
                    Some(foreign_records),
                    Some(exec_ctx.form_id),
                    Some(records),
                    Some(form_ref_to_id),
                    Some(lookup_memo),
                    Some(aggregate_memo),
                    Some(aggregate_prefilter_index_memo),
                    Some(aggregate_prefilter_conditions_memo),
                );

                // 1. Handle the filter
                if let Some(filter) = filter {
                    let is_truthy = match evaluate_compiled(filter, &resolver) {
                        Ok(v) => v.is_truthy(),
                        Err(e) => return Some(Err(e.into())),
                    };

                    if !is_truthy {
                        return None;
                    }
                }

                // 2. Compute the value that should be written.
                // Clear-status formulas still apply FILTER, but always blank out the target ECALC.
                let result_json = if is_clear_status {
                    serde_json::Value::Null
                } else {
                    match evaluate_compiled(formula, &resolver) {
                        Ok(v) => value_to_json(&v),
                        Err(e) => return Some(Err(e.into())),
                    }
                };

                let null_json = serde_json::Value::Null;
                let current_value = record_json.get(&target).unwrap_or(&null_json);

                // 3. Check for changes (replaces the second 'continue')
                if current_value == &result_json {
                    return None;
                }

                // 4. Construct the DTO
                let record_id = match record_json["@id"].as_str() {
                    Some(id) => id,
                    None => return Some(Err(anyhow!("record missing @id"))),
                };

                let fields = AHashMap::from([(target.clone(), result_json)]);

                Some(Ok(RecordUpdateChange::new(
                    form_id.clone(),
                    record_id.to_string(),
                    fields.into_iter().collect(),
                )))
            })
            .collect::<Result<Vec<RecordUpdateChange>>>()
    }

    /// Compiles filter and formula strings and derives column / foreign-form requirements per row.
    fn build_formula_execution_plans<'a>(
        &self,
        formulas: &'a [&CalculationFormulaRecord],
    ) -> Result<Vec<FormulaExecutionPlan<'a>>> {
        formulas
            .iter()
            .map(|formula_record| {
                let filter = formula_record
                    .filter
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|filter_text| {
                        self.formula_cache
                            .get_or_compile(filter_text)
                            .context(format!("failed to compile filter: {filter_text}"))
                    })
                    .transpose()?;
                let formula = self
                    .formula_cache
                    .get_or_compile(formula_record.formula.as_str())
                    .context(format!(
                        "failed to compile formula: {}",
                        formula_record.formula
                    ))?;
                let form_ref_to_id = self
                    .collect_referenced_form_ids(filter.as_deref(), formula.as_ref())
                    .context("failed to resolve lookup/aggregate form references")?;
                let foreign_forms_requiring_rows =
                    form_ref_to_id.values().cloned().collect::<AHashSet<_>>();
                let mut target_required_columns = AHashSet::new();
                let mut foreign_required_columns = AHashMap::new();
                if let Some(filter) = filter.as_deref() {
                    self.collect_required_columns_from_expr(
                        &filter.root,
                        None,
                        &form_ref_to_id,
                        &mut target_required_columns,
                        &mut foreign_required_columns,
                    )?;
                }
                self.collect_required_columns_from_expr(
                    &formula.root,
                    None,
                    &form_ref_to_id,
                    &mut target_required_columns,
                    &mut foreign_required_columns,
                )?;
                let mut foreign_filter_sets = AHashMap::new();
                if let Some(filter) = filter.as_deref() {
                    self.collect_foreign_filter_sets_from_expr(
                        &filter.root,
                        &form_ref_to_id,
                        &mut foreign_filter_sets,
                    )?;
                }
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
                    foreign_forms_requiring_rows,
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
        filter: Option<&CompiledExpression>,
        formula: &CompiledExpression,
    ) -> Result<AHashMap<String, String>> {
        let mut form_ref_to_id = AHashMap::new();
        if let Some(filter) = filter {
            self.collect_form_ids_from_expr(&filter.root, &mut form_ref_to_id)?;
        }
        self.collect_form_ids_from_expr(&formula.root, &mut form_ref_to_id)?;
        Ok(form_ref_to_id)
    }

    /// Walks an expression tree and records `LOOKUP` / `AGGREGATE` form literal arguments.
    fn collect_form_ids_from_expr(
        &self,
        expr: &CompiledExpr,
        form_ref_to_id: &mut AHashMap<String, String>,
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

    /// Returns the string literal at `args[idx]` when it is a string [`Value`](Value).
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
        form_ids: &AHashSet<String>,
        plans: &[FormulaExecutionPlan<'_>],
        foreign_filter_sets: &AHashMap<String, Vec<QueryFilterSet>>,
        counters: &mut FetchCounters,
    ) -> Result<AHashMap<String, Vec<serde_json::Value>>> {
        if form_ids.is_empty() {
            return Ok(AHashMap::new());
        }

        let mut required_by_form: AHashMap<String, AHashSet<String>> = AHashMap::new();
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
            let required_columns = required_by_form.get(&form_id).cloned().unwrap_or_default();
            let filter_sets = foreign_filter_sets.get(&form_id).cloned();
            async move {
                if use_query_rows {
                    let request =
                        build_query_rows_request(form_id.as_str(), &required_columns, filter_sets);
                    let try_query = async {
                        let rows = transport.query_rows(request).await?;
                        convert_query_rows(rows)
                    };
                    let (data, used_qr, fallback) = match try_query.await {
                        Ok(v) => (v, true, false),
                        Err(err) => {
                            tracing::warn!(
                                "query_rows failed for {} ({:?}), falling back to get_form_records",
                                form_id,
                                err
                            );
                            (
                                transport.get_form_records(form_id.as_str()).await?,
                                false,
                                true,
                            )
                        }
                    };
                    Ok((form_id, data, used_qr, fallback))
                } else {
                    let full = transport.get_form_records(form_id.as_str()).await;
                    full.map(|records| (form_id, records, false, false))
                }
            }
        });

        let joined = try_join_all(fetch_futures)
            .await
            .context("could not retrieve foreign form records from parallel fetch")?;

        let mut foreign_records = AHashMap::new();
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
        required_columns: &AHashSet<String>,
        counters: &mut FetchCounters,
    ) -> Result<Vec<serde_json::Value>> {
        if USE_QUERY_ROWS_FETCH {
            let request = build_query_rows_request(form_id, required_columns, None);
            let queried = self.transport.query_rows(request).await;
            match queried {
                Ok(rows) => {
                    counters.query_rows_calls += 1;
                    match convert_query_rows(rows) {
                        Ok(converted) => return Ok(converted),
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
        Ok(records)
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

        let matches: Vec<_> = self
            .db_tree
            .resources
            .iter()
            .filter(|r| {
                r.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with(form_ref))
            })
            .collect();

        if matches.is_empty() {
            return Err(anyhow::anyhow!(
                "form reference '{}' did not match any form id or label prefix",
                form_ref
            ));
        }

        let preferred = matches
            .iter()
            .copied()
            .filter(|resource| {
                resource
                    .label
                    .as_deref()
                    .is_some_and(|label| is_boundary_prefixed_match(label, form_ref))
            })
            .collect::<Vec<_>>();
        let candidates = if preferred.is_empty() {
            matches
        } else {
            preferred
        };

        match candidates.as_slice() {
            [single] => Ok(single.id.clone()),
            _ => {
                let labels = candidates
                    .iter()
                    .map(|r| format!("{} ({})", r.label.as_deref().unwrap_or("<unlabeled>"), r.id))
                    .join(", ");
                Err(anyhow::anyhow!(
                    "form reference '{}' is ambiguous; matches: {}",
                    form_ref,
                    labels
                ))
            }
        }
    }

    /// Collects dotted column paths referenced by variables (originating vs foreign) for query-rows.
    fn collect_required_columns_from_expr(
        &self,
        expr: &CompiledExpr,
        current_foreign_form: Option<&str>,
        form_ref_to_id: &AHashMap<String, String>,
        target_columns: &mut AHashSet<String>,
        foreign_columns: &mut AHashMap<String, AHashSet<String>>,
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
        form_ref_to_id: &AHashMap<String, String>,
        foreign_filter_sets: &mut AHashMap<String, Vec<QueryFilterSet>>,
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
    ) -> AHashMap<String, Vec<QueryFilterSet>> {
        let mut by_form: AHashMap<String, Vec<Vec<QueryFilterSet>>> = AHashMap::new();
        for plan in plans {
            for (form_id, sets) in &plan.foreign_filter_sets {
                by_form
                    .entry(form_id.clone())
                    .or_default()
                    .push(sets.clone());
            }
        }
        by_form
            .into_iter()
            .filter_map(|(form_id, groups)| {
                Self::merge_filter_set_groups(&groups).map(|merged| (form_id, merged))
            })
            .collect()
    }

    /// Safely merges multiple formula-derived filter groups for one form.
    ///
    /// Merge is allowed only when every group constrains the same set of columns. In that case,
    /// unioning per-column values yields a superset filter (no underfetch) while reducing overfetch
    /// versus loading the full form.
    fn merge_filter_set_groups(groups: &[Vec<QueryFilterSet>]) -> Option<Vec<QueryFilterSet>> {
        let first = groups.first()?;

        fn normalized_columns(group: &[QueryFilterSet]) -> Option<Vec<String>> {
            let mut columns = group
                .iter()
                .map(|set| set.column_formula.clone())
                .collect::<Vec<_>>();
            columns.sort();
            let mut deduped = columns.clone();
            deduped.dedup();
            if deduped.len() != columns.len() {
                return None;
            }
            Some(columns)
        }

        let expected_columns = normalized_columns(first)?;
        if groups
            .iter()
            .skip(1)
            .any(|group| normalized_columns(group).as_ref() != Some(&expected_columns))
        {
            return None;
        }

        let mut values_by_column: AHashMap<String, AHashSet<String>> = AHashMap::new();
        for group in groups {
            for set in group {
                values_by_column
                    .entry(set.column_formula.clone())
                    .or_default()
                    .extend(set.values.iter().cloned());
            }
        }

        let mut merged = expected_columns
            .into_iter()
            .map(|column| {
                let mut values = values_by_column
                    .remove(&column)
                    .unwrap_or_default()
                    .into_iter()
                    .collect::<Vec<_>>();
                values.sort();
                QueryFilterSet::new(column, values)
            })
            .collect::<Vec<_>>();
        merged.sort_by(|a, b| a.column_formula.cmp(&b.column_formula));
        Some(merged)
    }

    /// Turns a criteria expression into `QueryFilterSet` entries when it is a conjunction of simple equalities.
    fn extract_filter_sets_from_criteria(criteria: &CompiledExpr) -> Vec<QueryFilterSet> {
        fn gather(expr: &CompiledExpr, out: &mut Vec<QueryFilterSet>) -> bool {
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
                                out.push(QueryFilterSet::new(var_side, vec![value]));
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
        updates: Vec<RecordUpdateChange>,
    ) -> Result<Vec<String>> {
        let updates_count = updates.len();
        if updates_count == 0 {
            return Ok(Vec::new());
        }

        tracing::debug!(
            "applying {} updates to form {} (formula {}, repeat {}/{})",
            updates_count,
            exec_ctx.form_label,
            exec_ctx.formula_record.field_code,
            exec_ctx.repeat_idx + 1,
            exec_ctx.formula_record.repeat
        );

        tracing::debug!(
            "sending update_form_records call for {} updates",
            updates_count
        );
        let result = self
            .transport
            .update_form_records(RecordUpdateRequest::new(updates))
            .await
            .context("failed update_form_records call")?;

        tracing::info!(
            "updated {} form records in form {} (formula {}, repeat {}/{})",
            updates_count,
            exec_ctx.form_label,
            exec_ctx.formula_record.field_code,
            exec_ctx.repeat_idx + 1,
            exec_ctx.formula_record.repeat
        );

        match result {
            UpdateFormRecordsOutcome::Completed => Ok(Vec::new()),
            UpdateFormRecordsOutcome::EnqueuedJob { job_id } => Ok(vec![job_id]),
        }
    }
}

/// Builds a [`QueryRowsRequest`] for the given form id, optional filter sets, and required columns.
fn build_query_rows_request(
    form_id: &str,
    required_columns: &AHashSet<String>,
    filter_sets: Option<Vec<QueryFilterSet>>,
) -> QueryRowsRequest {
    let columns = std::iter::once({
        let mut c = QueryColumn::new("@id".into());
        c.expression = Some("_id".into());
        c
    })
    .chain(required_columns.iter().sorted().map(|name| {
        let mut c = QueryColumn::new(name.clone());
        c.expression = Some(name.clone());
        c
    }))
    .collect();

    let mut request = QueryRowsRequest::new(vec![QuerySource::new(form_id.to_string())], columns);
    request.filter_sets = filter_sets;
    request
}

/// Converts query-rows maps into the same JSON object shape used by full form fetches (`@id` + columns).
fn convert_query_rows(rows: Vec<serde_json::Value>) -> Result<Vec<serde_json::Value>> {
    for row in &rows {
        let obj = row
            .as_object()
            .context("query_rows returned a non-object row")?;
        if !obj.contains_key("@id") {
            anyhow::bail!("query_rows row missing @id column");
        }
    }
    Ok(rows)
}

/// Maps a formula [`Value`](Value) to a string suitable for a query-rows filter.
fn literal_to_filter_value(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => return None,
        Value::String(v) => v.clone(),
        Value::Number(v) => v.to_string(),
        Value::Bool(v) => v.to_string(),
    })
}

fn is_boundary_prefixed_match(label: &str, form_ref: &str) -> bool {
    label
        .strip_prefix(form_ref)
        .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('_'))
}

#[cfg(test)]
mod tests {
    use super::{is_boundary_prefixed_match, ExternalCalculationRunner};
    use openapi_activityinfo::models::QueryFilterSet;

    #[test]
    fn boundary_prefixed_match_accepts_exact_and_underscore() {
        assert!(is_boundary_prefixed_match("3.1", "3.1"));
        assert!(is_boundary_prefixed_match("3.1_Indicators", "3.1"));
    }

    #[test]
    fn boundary_prefixed_match_rejects_longer_alnum_continuation() {
        assert!(!is_boundary_prefixed_match("3.1A_Indicators", "3.1"));
        assert!(!is_boundary_prefixed_match("3.10_Indicators", "3.1"));
    }

    #[test]
    fn merge_filter_set_groups_unions_values_when_columns_match() {
        let groups = vec![
            vec![
                QueryFilterSet::new("A".to_string(), vec!["x".to_string()]),
                QueryFilterSet::new("B".to_string(), vec!["1".to_string()]),
            ],
            vec![
                QueryFilterSet::new("A".to_string(), vec!["y".to_string()]),
                QueryFilterSet::new("B".to_string(), vec!["2".to_string()]),
            ],
        ];

        let merged = ExternalCalculationRunner::merge_filter_set_groups(&groups)
            .expect("groups should merge");

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].column_formula, "A");
        assert_eq!(merged[0].values, vec!["x".to_string(), "y".to_string()]);
        assert_eq!(merged[1].column_formula, "B");
        assert_eq!(merged[1].values, vec!["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn merge_filter_set_groups_rejects_mismatched_column_sets() {
        let groups = vec![
            vec![QueryFilterSet::new("A".to_string(), vec!["x".to_string()])],
            vec![QueryFilterSet::new("B".to_string(), vec!["1".to_string()])],
        ];

        let merged = ExternalCalculationRunner::merge_filter_set_groups(&groups);
        assert!(merged.is_none());
    }
}
