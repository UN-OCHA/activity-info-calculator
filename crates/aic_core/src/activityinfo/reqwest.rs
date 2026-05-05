//! [`ActivityInfoTransport`] via the generated OpenAPI `reqwest` client.

use super::transport::{ActivityInfoTransport, UpdateFormRecordsOutcome};
use anyhow::{Context, Result};
use async_trait::async_trait;
use openapi_activityinfo::apis::configuration::Configuration;
use openapi_activityinfo::apis::{Api, ApiClient};
use openapi_activityinfo::models::{
    AuditDatabaseRequest, Database, DatabaseAudit, JobRequest, JobStatus, QueryRowsRequest, RecordUpdateChange,
    RecordUpdateRequest, StageImportResponse,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const IMPORT_JOB_FORMAT_HEADER: &str = "LINE DELIMITED JSON RECORDS";
const IMPORT_JOB_POLL_INTERVAL_MS: u64 = 5_000;
const IMPORT_JOB_MAX_POLLS: usize = 120;
const IMPORT_JOB_RECORD_THRESHOLD: usize = 200;
const UPDATE_FORM_RECORDS_BATCH_SIZE: usize = 300;
const UPDATE_FORM_RECORDS_MAX_CONCURRENCY: usize = 2;

/// Native / CLI ActivityInfo access using the generated OpenAPI [`ApiClient`] (`reqwest`).
pub struct ReqwestTransport {
    inner: Arc<ApiClient>,
    configuration: Arc<Configuration>,
    wait_for_batch_jobs: bool,
}

impl ReqwestTransport {
    /// Wrap an existing [`ApiClient`] (typically built from [`openapi_activityinfo::apis::configuration::Configuration`]).
    pub fn new(inner: Arc<ApiClient>, configuration: Arc<Configuration>) -> Self {
        Self {
            inner,
            configuration,
            wait_for_batch_jobs: false,
        }
    }

    pub fn with_wait_for_batch_jobs(mut self, wait_for_batch_jobs: bool) -> Self {
        self.wait_for_batch_jobs = wait_for_batch_jobs;
        self
    }
}

#[async_trait(?Send)]
impl ActivityInfoTransport for ReqwestTransport {
    async fn get_database_tree(&self, database_id: &str) -> Result<Database> {
        self.inner
            .default_api()
            .get_database_tree(database_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_database_tree: {e:?}"))
    }

    async fn get_form_records(&self, form_id: &str) -> Result<Vec<serde_json::Value>> {
        let rows = self
            .inner
            .default_api()
            .get_form_records(form_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_form_records: {e:?}"))?;
        Ok(rows
            .into_iter()
            .map(|row| serde_json::Value::Object(row.into_iter().collect()))
            .collect())
    }

    async fn query_rows(&self, request: QueryRowsRequest) -> Result<Vec<serde_json::Value>> {
        let rows = self
            .inner
            .default_api()
            .query_rows(request)
            .await
            .map_err(|e| anyhow::anyhow!("query_rows: {e:?}"))?;
        Ok(rows
            .into_iter()
            .map(|row| serde_json::Value::Object(row.into_iter().collect()))
            .collect())
    }

    async fn update_form_records(&self, dto: RecordUpdateRequest) -> Result<UpdateFormRecordsOutcome> {
        if dto.changes.len() >= IMPORT_JOB_RECORD_THRESHOLD {
            return self.update_form_records_via_job(dto).await;
        }

        self.update_form_records_legacy_batched(dto).await?;
        Ok(UpdateFormRecordsOutcome::Completed)
    }

    async fn audit_database(
        &self,
        database_id: &str,
        request: AuditDatabaseRequest,
    ) -> Result<DatabaseAudit> {
        self.inner
            .default_api()
            .audit_database(database_id, Some(request))
            .await
            .map_err(|e| anyhow::anyhow!("audit_database: {e:?}"))
    }

    async fn get_job_status(&self, job_id: &str) -> Result<JobStatus> {
        self.inner
            .default_api()
            .get_job_status(job_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_job_status: {e:?}"))
    }
}

impl ReqwestTransport {
    async fn update_form_records_legacy_batched(
        &self,
        mut dto: RecordUpdateRequest,
    ) -> Result<()> {
        let updates_count = dto.changes.len();
        if updates_count == 0 {
            return Ok(());
        }
        let batch_count = updates_count.div_ceil(UPDATE_FORM_RECORDS_BATCH_SIZE);
        tracing::debug!(
            "sending {} update_form_records batch(es) with batch_size={} and max_concurrency={}",
            batch_count,
            UPDATE_FORM_RECORDS_BATCH_SIZE,
            UPDATE_FORM_RECORDS_MAX_CONCURRENCY
        );

        for batch_idx in 0..batch_count {
            let split_at = dto
                .changes
                .len()
                .saturating_sub(UPDATE_FORM_RECORDS_BATCH_SIZE);
            let batch = dto.changes.split_off(split_at);
            self.post_update_form_records(RecordUpdateRequest::new(batch))
                .await
                .with_context(|| {
                    format!("failed legacy update_form_records batch {}", batch_idx + 1)
                })?;
        }

        Ok(())
    }

    async fn post_update_form_records(&self, dto: RecordUpdateRequest) -> Result<()> {
        self.inner
            .default_api()
            .update_form_records(Some(dto))
            .await
            .map_err(|e| anyhow::anyhow!("update_form_records: {e:?}"))
    }

    async fn update_form_records_via_job(
        &self,
        dto: RecordUpdateRequest,
    ) -> Result<UpdateFormRecordsOutcome> {
        if dto.changes.is_empty() {
            return Ok(UpdateFormRecordsOutcome::Completed);
        }

        let form_id = dto.changes[0].form_id.clone();
        if dto
            .changes
            .iter()
            .any(|change| change.form_id.as_str() != form_id.as_str())
        {
            anyhow::bail!("importRecords job requires a single form id per batch");
        }

        let stage_response = self.stage_import().await?;
        let mapped_changes = self
            .map_changes_to_form_field_ids(form_id.as_str(), &dto.changes)
            .await?;
        let payload = build_import_records_payload(&mapped_changes)?;
        self.upload_staged_import(stage_response.upload_url.as_str(), payload)
            .await?;
        let job_id = self
            .start_import_records_job(form_id.as_str(), stage_response.import_id.as_str())
            .await?;
        if self.wait_for_batch_jobs {
            self.poll_job_until_completion(job_id.as_str()).await?;
            Ok(UpdateFormRecordsOutcome::Completed)
        } else {
            Ok(UpdateFormRecordsOutcome::EnqueuedJob { job_id })
        }
    }

    async fn stage_import(&self) -> Result<StageImportResponse> {
        let url = format!("{}/imports/stage/direct", self.configuration.base_path);
        let mut request = self
            .configuration
            .client
            .post(url)
            .header("content-length", "0")
            .body(Vec::<u8>::new());
        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = request
            .send()
            .await
            .context("stage_import_direct request failed")?
            .error_for_status()
            .context("stage_import_direct returned non-success status")?;
        response
            .json::<StageImportResponse>()
            .await
            .context("stage_import_direct returned invalid response body")
    }

    async fn upload_staged_import(&self, upload_url: &str, payload: String) -> Result<()> {
        let upload_url = if upload_url.starts_with("http://") || upload_url.starts_with("https://")
        {
            upload_url.to_string()
        } else {
            let origin = base_origin(self.configuration.base_path.as_str())
                .context("invalid ActivityInfo base URL for staged upload")?;
            if upload_url.starts_with('/') {
                format!("{origin}{upload_url}")
            } else {
                format!("{origin}/{upload_url}")
            }
        };
        let mut request = self
            .configuration
            .client
            .put(upload_url.as_str())
            .header("content-type", "text/plain");
        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        request
            .body(payload)
            .send()
            .await
            .context("staged import upload request failed")?
            .error_for_status()
            .map(|_| ())
            .context("staged import upload returned non-success status")
    }

    async fn start_import_records_job(&self, form_id: &str, import_id: &str) -> Result<String> {
        let mut request = JobRequest::new();
        request.r#type = Some("importRecords".to_string());
        request.descriptor = Some(HashMap::from([
            (
                "formId".to_string(),
                serde_json::Value::String(form_id.to_string()),
            ),
            (
                "importId".to_string(),
                serde_json::Value::String(import_id.to_string()),
            ),
        ]));
        let response = self
            .inner
            .default_api()
            .start_job(Some(request))
            .await
            .map_err(|e| anyhow::anyhow!("start_job(importRecords): {e:?}"))?;
        response
            .id
            .context("start_job(importRecords) response missing job id")
    }

    async fn poll_job_until_completion(&self, job_id: &str) -> Result<()> {
        let mut last_state: Option<String> = None;
        let mut last_result: Option<serde_json::Value> = None;
        let mut last_error: Option<serde_json::Value> = None;
        for _ in 0..IMPORT_JOB_MAX_POLLS {
            let status = self
                .inner
                .default_api()
                .get_job_status(job_id)
                .await
                .map_err(|e| anyhow::anyhow!("get_job_status: {e:?}"))?;
            let state = status.state;
            last_state = state.map(|s| format!("{s:?}"));
            last_result = status
                .job_result
                .clone()
                .map(serde_json::to_value)
                .transpose()?;
            last_error = status.error.clone().map(serde_json::to_value).transpose()?;
            match state {
                Some(openapi_activityinfo::models::job_status::State::Completed) => return Ok(()),
                Some(openapi_activityinfo::models::job_status::State::Failed) => {
                    anyhow::bail!(
                        "importRecords job {} ended with FAILED (error={:?}, result={:?})",
                        status.id.unwrap_or_else(|| job_id.to_string()),
                        status.error,
                        status.job_result
                    );
                }
                _ => tokio::time::sleep(Duration::from_millis(IMPORT_JOB_POLL_INTERVAL_MS)).await,
            }
        }
        anyhow::bail!(
            "importRecords job {} did not complete after {} polls (last_state={:?}, last_error={:?}, last_result={:?})",
            job_id,
            IMPORT_JOB_MAX_POLLS,
            last_state,
            last_error,
            last_result
        )
    }

    async fn map_changes_to_form_field_ids(
        &self,
        form_id: &str,
        changes: &[RecordUpdateChange],
    ) -> Result<Vec<RecordUpdateChange>> {
        let schema_result = self
            .inner
            .default_api()
            .get_form_schema(form_id);
        let mut by_id: HashMap<String, String> = HashMap::new();
        let mut by_code: HashMap<String, String> = HashMap::new();
        let mut by_label: HashMap<String, String> = HashMap::new();
        match schema_result.await {
            Ok(schema) => {
                for field in schema.elements {
                    by_id.insert(field.id.clone(), field.id.clone());
                    if let Some(code) = field.code {
                        by_code.insert(code, field.id.clone());
                    }
                    by_label.insert(field.label, field.id);
                }
            }
            Err(err) => {
                tracing::warn!(
                    form_id = form_id,
                    error = ?err,
                    "get_form_schema typed decode failed, falling back to raw schema parsing"
                );
                self.populate_form_field_maps_from_raw_schema(
                    form_id,
                    &mut by_id,
                    &mut by_code,
                    &mut by_label,
                )
                .await?;
            }
        }

        let mut out = Vec::with_capacity(changes.len());
        for change in changes {
            let mut mapped_fields = HashMap::with_capacity(change.fields.len());
            for (key, value) in &change.fields {
                let resolved_id = by_id
                    .get(key)
                    .or_else(|| by_code.get(key))
                    .or_else(|| by_label.get(key))
                    .with_context(|| {
                        format!(
                            "no matching form field id for '{}' in form schema {}",
                            key, form_id
                        )
                    })?;
                mapped_fields.insert(resolved_id.clone(), value.clone());
            }
            out.push(RecordUpdateChange {
                form_id: change.form_id.clone(),
                record_id: change.record_id.clone(),
                parent_record_id: change.parent_record_id.clone(),
                deleted: change.deleted.clone(),
                fields: mapped_fields,
            });
        }

        Ok(out)
    }

    async fn populate_form_field_maps_from_raw_schema(
        &self,
        form_id: &str,
        by_id: &mut HashMap<String, String>,
        by_code: &mut HashMap<String, String>,
        by_label: &mut HashMap<String, String>,
    ) -> Result<()> {
        let url = format!("{}/forms/{form_id}/schema", self.configuration.base_path);
        let mut request = self.configuration.client.get(url);
        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let schema = request
            .send()
            .await
            .context("get_form_schema fallback request failed")?
            .error_for_status()
            .context("get_form_schema fallback returned non-success status")?
            .json::<serde_json::Value>()
            .await
            .context("get_form_schema fallback returned invalid response body")?;

        let elements = schema
            .get("elements")
            .and_then(serde_json::Value::as_array)
            .context("get_form_schema fallback response missing elements array")?;

        for element in elements {
            let Some(id) = element.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let id = id.to_string();
            by_id.insert(id.clone(), id.clone());
            if let Some(code) = element.get("code").and_then(serde_json::Value::as_str) {
                by_code.insert(code.to_string(), id.clone());
            }
            if let Some(label) = element.get("label").and_then(serde_json::Value::as_str) {
                by_label.insert(label.to_string(), id);
            }
        }

        Ok(())
    }
}

fn base_origin(base_url: &str) -> Option<&str> {
    let scheme_sep = base_url.find("://")?;
    let host_start = scheme_sep + 3;
    let host_end = base_url[host_start..]
        .find('/')
        .map(|idx| host_start + idx)
        .unwrap_or(base_url.len());
    Some(&base_url[..host_end])
}

fn build_import_records_payload(changes: &[RecordUpdateChange]) -> Result<String> {
    let mut fields = changes
        .iter()
        .flat_map(|change| change.fields.keys().cloned())
        .collect::<Vec<_>>();
    fields.sort();
    fields.dedup();

    let mut lines = Vec::with_capacity(changes.len() + 3);
    lines.push(IMPORT_JOB_FORMAT_HEADER.to_string());
    lines.push(changes.len().to_string());
    lines
        .push(serde_json::to_string(&fields).context("failed to encode import job fields header")?);

    for change in changes {
        let mut row = Vec::with_capacity(fields.len() + 1);
        row.push(serde_json::Value::String(change.record_id.clone()));
        for field_id in &fields {
            row.push(
                change
                    .fields
                    .get(field_id.as_str())
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            );
        }
        lines.push(serde_json::to_string(&row).context("failed to encode import job data row")?);
    }

    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::build_import_records_payload;
    use openapi_activityinfo::models::RecordUpdateChange;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn build_import_records_payload_includes_header_and_rows() {
        let updates = vec![
            RecordUpdateChange::new(
                "f1".to_string(),
                "r1".to_string(),
                HashMap::from([("A".to_string(), json!(1)), ("B".to_string(), json!("x"))]),
            ),
            RecordUpdateChange::new(
                "f1".to_string(),
                "r2".to_string(),
                HashMap::from([("A".to_string(), json!(2))]),
            ),
        ];

        let payload = build_import_records_payload(&updates).expect("payload should be built");
        let lines = payload.lines().collect::<Vec<_>>();
        assert_eq!(lines[0], "LINE DELIMITED JSON RECORDS");
        assert_eq!(lines[1], "2");
        assert_eq!(lines[2], "[\"A\",\"B\"]");
        assert_eq!(lines[3], "[\"r1\",1,\"x\"]");
        assert_eq!(lines[4], "[\"r2\",2,null]");
    }
}
