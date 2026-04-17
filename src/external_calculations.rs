use crate::utils;
use activity_info_sdk::apis::{Api, ApiClient, Error as ApiError};
use activity_info_sdk::models::{DatabaseTree, RecordUpdateDto, UpdateFormRecordsDto};
use aic::formulas::{
    evaluate_compiled, value_to_json, CompiledExpr, CompiledExpression, FormulaCache, JsonResolver,
    Value,
};
use anyhow::{Context, Result};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::PartialEq;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use tokio::task::JoinSet;

const CALCULATION_FORMULAS_FORM_PREFIX: &str = "0.3.4";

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
}

/* ---------- Runner Struct ---------- */

pub struct ExternalCalculationRunner {
    /// Cached database tree
    db_tree: DatabaseTree,
    /// ActivityInfo client
    api_client: Arc<ApiClient>,
    /// Caches compiled formulas to avoid recompiling repeated expressions.
    formula_cache: FormulaCache,
}

impl ExternalCalculationRunner {
    /// Create a new `ExternalCalculationRunner` instance from a given `db_id` and ActivityInfo
    /// `api_client`. Can fail if the tree for `db_id` cannot be retrieved.
    pub async fn new(db_id: &str, api_client: Arc<ApiClient>) -> Result<Self> {
        let db_tree = api_client
            .default_api()
            .get_database_tree_get(db_id)
            .await
            .context("could not get database tree")?;
        Ok(Self {
            api_client,
            db_tree,
            formula_cache: FormulaCache::default(),
        })
    }

    /// Run the external calculation pipeline for the `db_id` specified during initialization.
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

    /// Returns only external calculation records, sorted by execution order.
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

    /// Groups formula records by target form label while preserving first-seen form order.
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

    /// Retrieve and parse the calculation formula records from form 0.3.4.
    async fn get_calculation_formula_records(&self) -> Result<Vec<CalculationFormulaRecord>> {
        let calculation_formulas_form = self
            .db_tree
            .resources
            .iter()
            .find(|&res| res.label.starts_with(CALCULATION_FORMULAS_FORM_PREFIX))
            .expect("could not find form 0.3.4 in the database tree");
        let records_raw = self
            .api_client
            .default_api()
            .get_form_get(calculation_formulas_form.id.as_str())
            .await
            .context("could not retrieve calculation formula records")?;
        let records: Vec<CalculationFormulaRecord> = records_raw
            .into_iter()
            .map(|record| serde_json::from_value(record))
            .collect::<Result<Vec<_>, _>>()
            .context("failed to deserialize calculation formula records")?;
        Ok(records)
    }

    /// Executes all external formulas for a single target form.
    ///
    /// For each formula row:
    /// - compiles filter/formula expressions (using shared cache),
    /// - runs the configured repeat count,
    /// - re-fetches records on each repeat,
    /// - computes updates and applies only changed `*_ECALC` fields.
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
            .flat_map(|plan| plan.form_ref_to_id.values().cloned())
            .filter(|form_id| form_id.as_str() != form.id.as_str())
            .collect::<HashSet<_>>();
        let preload_start = Instant::now();
        let foreign_cache = self
            .fetch_foreign_records(&all_foreign_form_ids)
            .await
            .context("failed to preload foreign form records for formula evaluation")?;
        tracing::info!(
            "preloaded {} foreign forms for {} in {} us",
            foreign_cache.len(),
            form_label,
            preload_start.elapsed().as_micros()
        );

        for repeat_idx in 0..max_repeat {
            let repeat_start = Instant::now();
            let fetch_start = Instant::now();
            let records = self
                .fetch_form_records(form.id.as_str())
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
            tracing::info!(
                "repeat {}/{} for {}: records={}, formulas={}, updates={}, fetch_us={}, eval_us={}, update_us={}, total_us={}, lookup_memo_entries={}, aggregate_memo_entries={}",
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
                aggregate_memo.borrow().len()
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

    /// Builds per-record update DTOs for one formula/repeat pass over the current record snapshot.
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
                Ok(FormulaExecutionPlan {
                    formula_record,
                    filter,
                    formula,
                    form_ref_to_id,
                })
            })
            .collect()
    }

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

    fn collect_form_ids_from_expr(
        &self,
        expr: &CompiledExpr,
        form_ref_to_id: &mut HashMap<String, String>,
    ) -> Result<()> {
        match expr {
            CompiledExpr::Literal(_) | CompiledExpr::Variable(_) => {}
            CompiledExpr::Unary { expr, .. } => self.collect_form_ids_from_expr(expr, form_ref_to_id)?,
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

    fn string_literal_arg(args: &[CompiledExpr], idx: usize) -> Option<&str> {
        let arg = args.get(idx)?;
        if let CompiledExpr::Literal(Value::String(value)) = arg {
            Some(value.as_str())
        } else {
            None
        }
    }

    async fn fetch_foreign_records(
        &self,
        form_ids: &HashSet<String>,
    ) -> Result<HashMap<String, Arc<Vec<serde_json::Value>>>> {
        if form_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut tasks = JoinSet::new();
        for form_id in form_ids {
            let api_client = self.api_client.clone();
            let form_id = form_id.clone();
            tasks.spawn(async move {
                let records = api_client
                    .default_api()
                    .get_form_get(form_id.as_str())
                    .await;
                (form_id, records)
            });
        }

        let mut foreign_records = HashMap::new();
        while let Some(joined) = tasks.join_next().await {
            let (form_id, records_result) =
                joined.context("foreign records fetch task failed to join")?;
            let records = records_result
                .with_context(|| format!("could not retrieve foreign form records for {}", form_id))?;
            foreign_records.insert(form_id, Arc::new(records));
        }
        Ok(foreign_records)
    }

    async fn fetch_form_records(&self, form_id: &str) -> Result<Arc<Vec<serde_json::Value>>> {
        let records = self
            .api_client
            .default_api()
            .get_form_get(form_id)
            .await
            .with_context(|| format!("could not retrieve form records for {}", form_id))?;
        Ok(Arc::new(records))
    }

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

    /// Sends computed updates to ActivityInfo and logs repeat-aware progress.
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
            .api_client
            .default_api()
            .update_form_records_post(Some(UpdateFormRecordsDto { changes: updates }))
            .await;
        if let Err(err) = update_result {
            if let ApiError::ResponseError(response) = &err {
                tracing::error!(
                    "update form records failed with status {} and body: {}",
                    response.status,
                    response.content
                );
            }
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
