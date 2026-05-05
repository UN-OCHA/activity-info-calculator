//! [`ActivityInfoTransport`] via the generated OpenAPI `reqwest` client.

use super::transport::ActivityInfoTransport;
use anyhow::{Context, Result};
use async_trait::async_trait;
use openapi_activityinfo::apis::configuration::Configuration;
use openapi_activityinfo::apis::{Api, ApiClient};
use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsRequest, RecordUpdateDto, UpdateFormRecordsDto,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const IMPORT_JOB_FORMAT_HEADER: &str = "LINE DELIMITED JSON RECORDS";
const IMPORT_JOB_POLL_INTERVAL_MS: u64 = 5_000;
const IMPORT_JOB_MAX_POLLS: usize = 120;
const USE_IMPORT_RECORDS_JOB: bool = true;
const UPDATE_FORM_RECORDS_BATCH_SIZE: usize = 300;
const UPDATE_FORM_RECORDS_MAX_CONCURRENCY: usize = 2;

/// Native / CLI ActivityInfo access using the generated OpenAPI [`ApiClient`] (`reqwest`).
pub struct ReqwestTransport {
    inner: Arc<ApiClient>,
    configuration: Arc<Configuration>,
}

impl ReqwestTransport {
    /// Wrap an existing [`ApiClient`] (typically built from [`openapi_activityinfo::apis::configuration::Configuration`]).
    pub fn new(inner: Arc<ApiClient>, configuration: Arc<Configuration>) -> Self {
        Self {
            inner,
            configuration,
        }
    }
}

#[async_trait(?Send)]
impl ActivityInfoTransport for ReqwestTransport {
    async fn get_database_tree(&self, database_id: &str) -> Result<DatabaseTree> {
        self.inner
            .default_api()
            .get_database_tree_get(database_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_database_tree: {e:?}"))
    }

    async fn get_form_records(&self, form_id: &str) -> Result<Vec<serde_json::Value>> {
        self.inner
            .default_api()
            .get_form_get(form_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_form: {e:?}"))
    }

    async fn query_rows(&self, request: QueryRowsRequest) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/query/rows", self.configuration.base_path);
        let mut req = self
            .configuration
            .client
            .post(url)
            .header("content-type", "application/json");

        if let Some(user_agent) = &self.configuration.user_agent {
            req = req.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            req = req.header("authorization", format!("Bearer {token}"));
        }

        req.json(&request)
            .send()
            .await
            .context("query_rows request failed")?
            .error_for_status()
            .context("query_rows returned non-success status")?
            .json::<Vec<serde_json::Value>>()
            .await
            .context("query_rows JSON decode failed")
    }

    async fn update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        if USE_IMPORT_RECORDS_JOB {
            return self.update_form_records_via_job(dto).await;
        }

        self.update_form_records_legacy_batched(dto).await
    }
}

impl ReqwestTransport {
    async fn update_form_records_legacy_batched(&self, mut dto: UpdateFormRecordsDto) -> Result<()> {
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
            let split_at = dto.changes.len().saturating_sub(UPDATE_FORM_RECORDS_BATCH_SIZE);
            let batch = dto.changes.split_off(split_at);
            self.post_update_form_records(UpdateFormRecordsDto { changes: batch })
                .await
                .with_context(|| format!("failed legacy update_form_records batch {}", batch_idx + 1))?;
        }

        Ok(())
    }

    async fn post_update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        let url = format!("{}/update", self.configuration.base_path);
        let mut request = self
            .configuration
            .client
            .post(url)
            .header("content-type", "application/json");

        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }

        request
            .json(&dto)
            .send()
            .await
            .context("update_form_records request failed")?
            .error_for_status()
            .map(|_| ())
            .context("failed to push record updates to ActivityInfo")
    }
}

#[derive(Debug, Deserialize)]
struct StageImportResponse {
    #[serde(rename = "uploadUrl")]
    upload_url: String,
    #[serde(rename = "importId")]
    import_id: String,
}

#[derive(Debug, Serialize)]
struct StartJobRequest<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    descriptor: StartImportRecordsDescriptor<'a>,
}

#[derive(Debug, Serialize)]
struct StartImportRecordsDescriptor<'a> {
    #[serde(rename = "formId")]
    form_id: &'a str,
    #[serde(rename = "importId")]
    import_id: &'a str,
}

#[derive(Debug, Deserialize)]
struct JobStatusResponse {
    id: String,
    state: String,
    #[serde(default)]
    result: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

impl ReqwestTransport {
    async fn update_form_records_via_job(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        if dto.changes.is_empty() {
            return Ok(());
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
        self.poll_job_until_completion(job_id.as_str()).await
    }

    async fn stage_import(&self) -> Result<StageImportResponse> {
        let url = format!("{}/imports/stage/direct", self.configuration.base_path);
        let mut request = self.configuration.client.post(url);
        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        request = request.header("content-type", "application/json");
        request
            .body("{}")
            .send()
            .await
            .context("imports/stage request failed")?
            .error_for_status()
            .context("imports/stage returned non-success status")?
            .json::<StageImportResponse>()
            .await
            .context("imports/stage JSON decode failed")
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
        let url = format!("{}/jobs", self.configuration.base_path);
        let request = StartJobRequest {
            kind: "importRecords",
            descriptor: StartImportRecordsDescriptor { form_id, import_id },
        };
        let mut request_builder = self
            .configuration
            .client
            .post(url)
            .header("content-type", "application/json");
        if let Some(user_agent) = &self.configuration.user_agent {
            request_builder = request_builder.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request_builder = request_builder.header("authorization", format!("Bearer {token}"));
        }
        let response = request_builder
            .json(&request)
            .send()
            .await
            .context("start importRecords job request failed")?
            .error_for_status()
            .context("start importRecords job returned non-success status")?
            .json::<JobStatusResponse>()
            .await
            .context("start importRecords job JSON decode failed")?;
        Ok(response.id)
    }

    async fn poll_job_until_completion(&self, job_id: &str) -> Result<()> {
        let url = format!("{}/jobs/{job_id}", self.configuration.base_path);
        let mut last_state: Option<String> = None;
        let mut last_result: Option<serde_json::Value> = None;
        let mut last_error: Option<serde_json::Value> = None;
        for _ in 0..IMPORT_JOB_MAX_POLLS {
            let mut request = self.configuration.client.get(url.as_str());
            if let Some(user_agent) = &self.configuration.user_agent {
                request = request.header("user-agent", user_agent.as_str());
            }
            if let Some(token) = &self.configuration.bearer_access_token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            let status = request
                .send()
                .await
                .context("get job status request failed")?
                .error_for_status()
                .context("get job status returned non-success status")?
                .json::<JobStatusResponse>()
                .await
                .context("get job status JSON decode failed")?;
            last_state = Some(status.state.clone());
            last_result = status.result.clone();
            last_error = status.error.clone();
            let normalized_state = status.state.to_ascii_uppercase();
            match normalized_state.as_str() {
                "COMPLETED" => return Ok(()),
                "FAILED" | "CANCELLED" => {
                    anyhow::bail!(
                        "importRecords job {} ended with state {} (error={:?}, result={:?})",
                        status.id,
                        status.state,
                        status.error,
                        status.result
                    );
                }
                _ => std::thread::sleep(Duration::from_millis(IMPORT_JOB_POLL_INTERVAL_MS)),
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
        changes: &[RecordUpdateDto],
    ) -> Result<Vec<RecordUpdateDto>> {
        let schema = self
            .inner
            .default_api()
            .get_form_schema_get(form_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_form_schema_get: {e:?}"))?;

        let mut by_id: HashMap<String, String> = HashMap::new();
        let mut by_code: HashMap<String, String> = HashMap::new();
        let mut by_label: HashMap<String, String> = HashMap::new();
        for field in schema.elements {
            by_id.insert(field.id.clone(), field.id.clone());
            if let Some(code) = field.code {
                by_code.insert(code, field.id.clone());
            }
            by_label.insert(field.label, field.id);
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
            out.push(RecordUpdateDto {
                form_id: change.form_id.clone(),
                record_id: change.record_id.clone(),
                parent_record_id: change.parent_record_id.clone(),
                deleted: change.deleted.clone(),
                fields: mapped_fields,
            });
        }

        Ok(out)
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

fn build_import_records_payload(changes: &[RecordUpdateDto]) -> Result<String> {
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
    use openapi_activityinfo::models::RecordUpdateDto;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn build_import_records_payload_includes_header_and_rows() {
        let updates = vec![
            RecordUpdateDto::new(
                "f1".to_string(),
                "r1".to_string(),
                HashMap::from([("A".to_string(), json!(1)), ("B".to_string(), json!("x"))]),
            ),
            RecordUpdateDto::new(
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
