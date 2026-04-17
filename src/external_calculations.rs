use crate::utils;
use activity_info_sdk::apis::{Api, ApiClient, Error as ApiError};
use activity_info_sdk::models::{DatabaseTree, RecordUpdateDto, Resource, UpdateFormRecordsDto};
use aic::formulas::{evaluate_compiled, value_to_json, FormulaCache, JsonResolver};
use anyhow::{Context, Result};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use std::cmp::PartialEq;
use std::collections::HashMap;
use std::sync::Arc;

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

/* ---------- Runner Struct ---------- */

pub struct ExternalCalculationRunner {
    /// Cached database tree
    db_tree: DatabaseTree,
    /// ActivityInfo client
    api_client: Arc<ApiClient>,
    /// Form label -> form id mapping
    form_ids: HashMap<String, String>,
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
            form_ids: HashMap::new(),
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

        self.preload_form_ids(&external_records)?;
        tracing::info!("preloaded {} linked forms", self.form_ids.len());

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

    /// Load form ids referenced by formulas for quick retrieval during processing.
    fn preload_form_ids(&mut self, records: &[&CalculationFormulaRecord]) -> Result<()> {
        let forms: Vec<&Resource> = records
            .iter()
            .map(|record| record.form_label.clone())
            .unique()
            .map(|label| {
                self.db_tree
                    .resources
                    .iter()
                    .find(|res| res.label == label)
                    .context(format!("could not find form {}", label))
            })
            .collect::<Result<Vec<_>, _>>()?;

        for form in forms {
            self.form_ids.insert(form.label.clone(), form.id.clone());
        }
        Ok(())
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
        let form_id = self
            .form_ids
            .get(form_label)
            .with_context(|| format!("could not find cached form id for {}", form_label))?;

        for formula_record in formulas {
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
            for repeat_idx in 0..formula_record.repeat {
                let exec_ctx = FormulaExecutionContext {
                    form_label,
                    form_id,
                    formula_record,
                    repeat_idx,
                };
                let records = self
                    .api_client
                    .default_api()
                    .get_form_get(form_id.as_str())
                    .await
                    .context(format!(
                        "could not retrieve form records for {}",
                        form_label
                    ))?;
                let updates =
                    self.build_updates(&exec_ctx, &records, filter.as_ref(), formula.as_ref())?;
                self.apply_updates(&exec_ctx, updates).await?;
            }
        }

        Ok(())
    }

    /// Builds per-record update DTOs for one formula/repeat pass over the current record snapshot.
    fn build_updates(
        &self,
        exec_ctx: &FormulaExecutionContext,
        records: &[serde_json::Value],
        filter: &aic::formulas::CompiledExpression,
        formula: &aic::formulas::CompiledExpression,
    ) -> Result<Vec<RecordUpdateDto>> {
        let target = format!("{}_ECALC", exec_ctx.formula_record.field_code);
        let mut updates_by_record: HashMap<String, HashMap<String, serde_json::Value>> =
            HashMap::new();

        for record_json in records {
            let resolver = JsonResolver::new(record_json, None);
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
