use crate::state::{RunStatus, SchedulerConfig, SchedulerSnapshot};
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use reqwest::RequestBuilder;

pub struct CloudflareService {
    client: reqwest::Client,
    base_url: String,
    cf_account_id: Option<String>,
    cf_script_name: Option<String>,
    cf_api_token: Option<String>,
    cf_worker_environment: String,
}

#[derive(Debug, serde::Deserialize)]
struct CloudflareApiEnvelope<T> {
    result: T,
}

#[derive(Debug, serde::Deserialize)]
struct CloudflareSchedule {
    cron: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum CloudflareSchedulesResult {
    Direct(Vec<CloudflareSchedule>),
    Wrapped { schedules: Vec<CloudflareSchedule> },
}

#[derive(Debug, serde::Deserialize)]
struct GraphQlEnvelope {
    data: Option<serde_json::Value>,
    errors: Option<Vec<GraphQlError>>,
}

#[derive(Debug, serde::Deserialize)]
struct GraphQlError {
    message: String,
}

#[derive(Debug, Clone)]
pub struct ExecutionMarkersResult {
    pub markers: Vec<(DateTime<Utc>, RunStatus)>,
    pub accounts_count: usize,
    pub fetched_rows: usize,
    pub script_matched_rows: usize,
    pub timestamp_rows: usize,
    pub sample_script_names: Vec<String>,
    pub graphql_errors: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct ExecutionLogResult {
    pub source: String,
    pub lines: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RunStatus;
    use std::collections::HashMap;

    #[test]
    fn scheduler_snapshot_payload_roundtrip() {
        let payload = SchedulerSnapshot {
            config: SchedulerConfig {
                database_ids: vec!["db1".to_string(), "db2".to_string()],
            },
            runs: vec![crate::state::RunRecord {
                slot_epoch_ms: 1_744_000_000_000,
                per_database: HashMap::from([
                    ("db1".to_string(), RunStatus::Success),
                    ("db2".to_string(), RunStatus::Failed),
                ]),
            }],
        };

        let json = serde_json::to_string(&payload).expect("serialize");
        let decoded: SchedulerSnapshot = serde_json::from_str(&json).expect("deserialize");

        assert_eq!(decoded.config.database_ids.len(), 2);
        assert_eq!(decoded.runs.len(), 1);
        assert_eq!(
            decoded.runs[0].per_database.get("db2"),
            Some(&RunStatus::Failed)
        );
    }
}

impl CloudflareService {
    pub fn from_env() -> Result<Self> {
        let base_url = std::env::var("AIC_SCHEDULER_WORKER_URL")
            .context("Missing AIC_SCHEDULER_WORKER_URL env var")?;
        let token = std::env::var("CLOUDFLARE_API_TOKEN")
            .context("Missing CLOUDFLARE_API_TOKEN env var")?;

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            "x-admin-token",
            HeaderValue::from_str(token.as_str()).context("invalid CLOUDFLARE_API_TOKEN")?,
        );

        let client = reqwest::Client::builder()
            .default_headers(headers)
            .build()
            .context("create scheduler HTTP client")?;

        Ok(Self {
            client,
            base_url,
            cf_account_id: std::env::var("CLOUDFLARE_ACCOUNT_ID").ok(),
            cf_script_name: std::env::var("CLOUDFLARE_WORKER_SCRIPT").ok(),
            cf_api_token: std::env::var("CLOUDFLARE_API_TOKEN").ok(),
            cf_worker_environment: std::env::var("CLOUDFLARE_WORKER_ENV")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "production".to_string()),
        })
    }

    pub async fn fetch_snapshot(&self, limit: usize) -> Result<SchedulerSnapshot> {
        let url = format!("{}/api/scheduler/snapshot?limit={limit}", self.base_url);
        let snapshot = self
            .client
            .get(url)
            .send()
            .await
            .context("request scheduler snapshot")?
            .error_for_status()
            .context("scheduler snapshot status error")?
            .json::<SchedulerSnapshot>()
            .await
            .context("deserialize scheduler snapshot")?;
        Ok(snapshot)
    }

    pub async fn save_config(&self, config: &SchedulerConfig) -> Result<SchedulerConfig> {
        let url = format!("{}/api/scheduler/config", self.base_url);
        let updated = self
            .client
            .put(url)
            .json(config)
            .send()
            .await
            .context("request config update")?
            .error_for_status()
            .context("config update status error")?
            .json::<SchedulerConfig>()
            .await
            .context("deserialize updated config")?;
        Ok(updated)
    }

    pub async fn fetch_cloudflare_cadence(&self) -> Result<Option<String>> {
        let (Some(account_id), Some(script_name)) =
            (self.cf_account_id.as_ref(), self.cf_script_name.as_ref())
        else {
            return Ok(None);
        };
        if !self.has_cloudflare_auth() {
            return Ok(None);
        }

        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/scripts/{}/schedules",
            account_id, script_name
        );
        let payload = self
            .apply_cloudflare_auth(self.client.get(url))
            .send()
            .await
            .context("request cloudflare schedules")?
            .error_for_status()
            .context("cloudflare schedules status error")?
            .json::<CloudflareApiEnvelope<CloudflareSchedulesResult>>()
            .await
            .context("deserialize cloudflare schedules")?;
        let schedules = match payload.result {
            CloudflareSchedulesResult::Direct(schedules) => schedules,
            CloudflareSchedulesResult::Wrapped { schedules } => schedules,
        };
        Ok(schedules.first().map(|schedule| schedule.cron.clone()))
    }

    pub async fn update_cloudflare_trigger(&self, cadence: &str) -> Result<()> {
        let (Some(account_id), Some(script_name)) =
            (self.cf_account_id.as_ref(), self.cf_script_name.as_ref())
        else {
            anyhow::bail!(
                "Missing Cloudflare env vars (CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_WORKER_SCRIPT)"
            );
        };
        if !self.has_cloudflare_auth() {
            anyhow::bail!(
                "Missing Cloudflare auth (set CLOUDFLARE_API_TOKEN or AIC_SCHEDULER_ADMIN_TOKEN)"
            );
        }

        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/scripts/{}/schedules",
            account_id, script_name
        );
        let payload = vec![serde_json::json!({ "cron": cadence })];

        self.apply_cloudflare_auth(self.client.put(url))
            .json(&payload)
            .send()
            .await
            .context("request cloudflare schedule update")?
            .error_for_status()
            .context("cloudflare schedule update status error")?;
        Ok(())
    }

    pub async fn fetch_recent_execution_markers(
        &self,
        interval_minutes: i64,
        max_slots: usize,
    ) -> Result<ExecutionMarkersResult> {
        let Some(account_id) = self.cf_account_id.as_deref() else {
            return Ok(ExecutionMarkersResult {
                markers: Vec::new(),
                accounts_count: 0,
                fetched_rows: 0,
                script_matched_rows: 0,
                timestamp_rows: 0,
                sample_script_names: Vec::new(),
                graphql_errors: vec!["Missing CLOUDFLARE_ACCOUNT_ID".to_string()],
                source: "none".to_string(),
            });
        };
        let Some(script_name) = self.cf_script_name.as_ref() else {
            return Ok(ExecutionMarkersResult {
                markers: Vec::new(),
                accounts_count: 0,
                fetched_rows: 0,
                script_matched_rows: 0,
                timestamp_rows: 0,
                sample_script_names: Vec::new(),
                graphql_errors: vec!["Missing CLOUDFLARE_WORKER_SCRIPT".to_string()],
                source: "none".to_string(),
            });
        };
        if !self.has_cloudflare_auth() {
            return Ok(ExecutionMarkersResult {
                markers: Vec::new(),
                accounts_count: 0,
                fetched_rows: 0,
                script_matched_rows: 0,
                timestamp_rows: 0,
                sample_script_names: Vec::new(),
                graphql_errors: vec!["Missing CLOUDFLARE_API_TOKEN".to_string()],
                source: "none".to_string(),
            });
        }

        let end = Utc::now();
        let span_minutes = (interval_minutes.max(1) * max_slots as i64).max(7 * 24 * 60);
        let start = end - Duration::minutes(span_minutes);
        self.fetch_execution_markers_via_scheduled_graphql(account_id, script_name, start, end)
            .await
    }

    pub async fn fetch_execution_logs_for_slot(
        &self,
        slot_start: DateTime<Utc>,
        interval_minutes: i64,
    ) -> Result<ExecutionLogResult> {
        let Some(account_id) = self.cf_account_id.as_deref() else {
            anyhow::bail!("Missing CLOUDFLARE_ACCOUNT_ID");
        };
        let Some(script_name) = self.cf_script_name.as_ref() else {
            anyhow::bail!("Missing CLOUDFLARE_WORKER_SCRIPT");
        };
        if !self.has_cloudflare_auth() {
            anyhow::bail!("Missing CLOUDFLARE_API_TOKEN");
        }

        let safe_interval = interval_minutes.max(1);
        let start = slot_start - Duration::minutes(1);
        let end = slot_start + Duration::minutes(safe_interval + 1);
        let summary = self
            .fetch_logs_via_scheduled_graphql(account_id, script_name, start, end)
            .await?;
        Ok(ExecutionLogResult {
            source: "graphql_scheduled".to_string(),
            lines: summary,
        })
    }

    async fn fetch_execution_markers_via_scheduled_graphql(
        &self,
        account_id: &str,
        script_name: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<ExecutionMarkersResult> {
        let query = r#"
query getScheduleHistoryQuery($accountTag: string, $filter: ZoneWorkersRequestsFilter_InputObject) {
  viewer {
    accounts(filter: { accountTag: $accountTag }) {
      workersInvocationsScheduled(limit: 100, filter: $filter, orderBy: [datetime_DESC]) {
        cron
        scriptName
        datetime
        status
        cpuTimeUs
      }
    }
  }
}
"#;
        let body = serde_json::json!({
            "operationName": "getScheduleHistoryQuery",
            "variables": {
                "accountTag": account_id,
                "filter": {
                    "AND": [{
                        "datetime_leq": end.to_rfc3339(),
                        "datetime_geq": start.to_rfc3339(),
                        "scriptName": script_name,
                        "environmentName": self.cf_worker_environment,
                    }]
                }
            },
            "query": query
        });
        let payload = self
            .apply_cloudflare_auth(
                self.client
                    .post("https://api.cloudflare.com/client/v4/graphql"),
            )
            .json(&body)
            .send()
            .await
            .context("request cloudflare graphql scheduled history")?;
        let status = payload.status();
        let payload = if status.is_success() {
            payload
        } else {
            let body = payload
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!(
                "cloudflare graphql scheduled history status error: {} body={}",
                status,
                body
            );
        }
        .json::<GraphQlEnvelope>()
        .await
        .context("deserialize cloudflare graphql scheduled history response")?;

        let graphql_errors = payload
            .errors
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>();
        if payload.data.is_none() && !graphql_errors.is_empty() {
            anyhow::bail!(graphql_errors.join(" | "));
        }
        let accounts = payload
            .data
            .as_ref()
            .and_then(|d| d.get("viewer"))
            .and_then(|v| v.get("accounts"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let accounts_count = accounts.len();
        let invocations = accounts
            .first()
            .and_then(|account| account.get("workersInvocationsScheduled"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut markers = Vec::new();
        let mut script_matched_rows = 0usize;
        let mut timestamp_rows = 0usize;
        let mut sample_script_names = Vec::<String>::new();
        let expected_script = script_name.to_ascii_lowercase();
        for invocation in &invocations {
            let script_name_value = invocation
                .get("scriptName")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !script_name_value.is_empty() && sample_script_names.len() < 5 {
                sample_script_names.push(script_name_value.clone());
            }
            if !script_name_value.is_empty()
                && script_name_value != expected_script
                && !script_name_value.contains(expected_script.as_str())
                && !expected_script.contains(script_name_value.as_str())
            {
                continue;
            }
            script_matched_rows += 1;
            let datetime_str = invocation.get("datetime").and_then(|v| v.as_str());
            let Some(datetime_str) = datetime_str else {
                continue;
            };
            let Ok(ts) =
                DateTime::parse_from_rfc3339(datetime_str).map(|dt| dt.with_timezone(&Utc))
            else {
                continue;
            };
            timestamp_rows += 1;
            let status_raw = invocation
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let status = if status_raw.contains("fail") || status_raw.contains("error") {
                RunStatus::Failed
            } else {
                RunStatus::Success
            };
            markers.push((ts, status));
        }
        markers.sort_by_key(|(ts, _)| *ts);

        Ok(ExecutionMarkersResult {
            markers,
            accounts_count,
            fetched_rows: invocations.len(),
            script_matched_rows,
            timestamp_rows,
            sample_script_names,
            graphql_errors,
            source: "graphql_scheduled".to_string(),
        })
    }

    async fn fetch_logs_via_scheduled_graphql(
        &self,
        account_id: &str,
        script_name: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<String>> {
        let query = r#"
query getScheduleHistoryQuery($accountTag: string, $filter: ZoneWorkersRequestsFilter_InputObject) {
  viewer {
    accounts(filter: { accountTag: $accountTag }) {
      workersInvocationsScheduled(limit: 100, filter: $filter, orderBy: [datetime_DESC]) {
        cron
        scriptName
        datetime
        status
        cpuTimeUs
      }
    }
  }
}
"#;
        let body = serde_json::json!({
            "operationName": "getScheduleHistoryQuery",
            "variables": {
                "accountTag": account_id,
                "filter": {
                    "AND": [{
                        "datetime_leq": end.to_rfc3339(),
                        "datetime_geq": start.to_rfc3339(),
                        "scriptName": script_name,
                        "environmentName": self.cf_worker_environment,
                    }]
                }
            },
            "query": query
        });
        let payload = self
            .apply_cloudflare_auth(
                self.client
                    .post("https://api.cloudflare.com/client/v4/graphql"),
            )
            .json(&body)
            .send()
            .await
            .context("request cloudflare graphql scheduled slot logs")?;
        let status = payload.status();
        let payload = if status.is_success() {
            payload
        } else {
            let body = payload
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!(
                "cloudflare graphql scheduled slot logs status error: {} body={}",
                status,
                body
            );
        }
        .json::<GraphQlEnvelope>()
        .await
        .context("deserialize cloudflare graphql scheduled slot logs response")?;
        let graphql_errors = payload
            .errors
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>();
        if payload.data.is_none() && !graphql_errors.is_empty() {
            anyhow::bail!(graphql_errors.join(" | "));
        }
        let invocations = payload
            .data
            .as_ref()
            .and_then(|d| d.get("viewer"))
            .and_then(|v| v.get("accounts"))
            .and_then(|v| v.as_array())
            .and_then(|accounts| accounts.first())
            .and_then(|account| account.get("workersInvocationsScheduled"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut lines = Vec::<String>::new();
        for invocation in &invocations {
            let ts = invocation
                .get("datetime")
                .and_then(|v| v.as_str())
                .unwrap_or("-");
            let status = invocation
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let cpu = invocation
                .get("cpuTimeUs")
                .and_then(|v| v.as_i64())
                .map(|v| format!(" cpu={}us", v))
                .unwrap_or_default();
            let cron = invocation
                .get("cron")
                .and_then(|v| v.as_str())
                .unwrap_or("-");
            lines.push(format!("{ts} status={status}{cpu} cron={cron}"));
        }
        if lines.is_empty() {
            lines.push("No scheduled invocation entries matched this slot.".to_string());
        }
        Ok(lines)
    }

    fn apply_cloudflare_auth(&self, req: RequestBuilder) -> RequestBuilder {
        if let Some(token) = self.cf_api_token.as_ref() {
            return req.header("Authorization", format!("Bearer {}", token));
        }
        req
    }

    fn has_cloudflare_auth(&self) -> bool {
        self.cf_api_token.is_some()
    }
}
