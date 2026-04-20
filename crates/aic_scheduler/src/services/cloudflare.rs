use crate::state::{RunStatus, SchedulerConfig, SchedulerSnapshot};
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use reqwest::RequestBuilder;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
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
    pub db_markers: HashMap<String, Vec<(DateTime<Utc>, RunStatus)>>,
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
        let api_token = std::env::var("CLOUDFLARE_API_TOKEN")
            .context("Missing CLOUDFLARE_API_TOKEN env var")?;

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            "x-admin-token",
            HeaderValue::from_str(api_token.as_str()).context("invalid CLOUDFLARE_API_TOKEN")?,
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
        let response = self
            .client
            .get(url)
            .send()
            .await
            .context("request scheduler snapshot")?;
        let status = response.status();
        let snapshot = if status.is_success() {
            response
        } else {
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!("scheduler snapshot status error: {} body={}", status, body);
        }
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
                "Missing Cloudflare auth (set CLOUDFLARE_API_TOKEN)"
            );
        }

        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/scripts/{}/schedules",
            account_id, script_name
        );
        let payload = vec![serde_json::json!({ "cron": cadence })];

        let response = self
            .apply_cloudflare_auth(self.client.put(url))
            .json(&payload)
            .send()
            .await
            .context("request cloudflare schedule update")?;
        let status = response.status();
        if !status.is_success() {
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!(
                "cloudflare schedule update status error: {} body={}",
                status,
                body
            );
        }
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
                db_markers: HashMap::new(),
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
                db_markers: HashMap::new(),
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
                db_markers: HashMap::new(),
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
        let mut result = self
            .fetch_execution_markers_via_scheduled_graphql(account_id, script_name, start, end)
            .await?;
        if let Ok(failed_slots) = self
            .fetch_failed_slots_via_observability(
                account_id,
                script_name,
                start,
                end,
                interval_minutes.max(1),
            )
            .await
        {
            for (ts, status) in &mut result.markers {
                let slot_ms = Self::floor_epoch_ms_to_slot(ts.timestamp_millis(), interval_minutes.max(1));
                if failed_slots.contains(&slot_ms) {
                    *status = RunStatus::Failed;
                }
            }
        }
        if let Ok(db_markers) = self
            .fetch_db_markers_via_observability(
                account_id,
                script_name,
                start,
                end,
                interval_minutes.max(1),
            )
            .await
        {
            result.db_markers = db_markers;
        }
        Ok(result)
    }

    pub async fn fetch_execution_logs_for_slot(
        &self,
        slot_start: DateTime<Utc>,
        interval_minutes: i64,
        selected_db_id: Option<&str>,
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
        let observability_result = self
            .fetch_logs_via_observability(account_id, script_name, start, end)
            .await;
        if let Ok(lines) = observability_result {
            let lines = if let Some(db_id) = selected_db_id {
                if db_id == "__cloudflare_worker_executions__" {
                    lines
                } else {
                    lines
                        .into_iter()
                        .filter(|line| line.contains(&format!("db_id={db_id}")))
                        .collect::<Vec<_>>()
                }
            } else {
                lines
            };
            return Ok(ExecutionLogResult {
                source: "observability".to_string(),
                lines: if lines.is_empty() {
                    vec!["No database-specific log lines matched this slot.".to_string()]
                } else {
                    lines
                },
            });
        }
        let observability_err = observability_result
            .err()
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown observability error".to_string());
        if selected_db_id.is_some() {
            return Ok(ExecutionLogResult {
                source: "observability_db_only".to_string(),
                lines: vec![
                    format!("Observability logs unavailable for this DB slot: {observability_err}"),
                    "DB rows use strict DB-only semantics; no global fallback is shown.".to_string(),
                ],
            });
        }
        let summary = self
            .fetch_logs_via_scheduled_graphql(account_id, script_name, start, end)
            .await?;
        let mut lines = vec![
            format!("Observability logs unavailable for this slot: {observability_err}"),
            "Showing scheduled invocation summary fallback:".to_string(),
            String::new(),
        ];
        lines.extend(summary);
        Ok(ExecutionLogResult {
            source: "graphql_scheduled_fallback".to_string(),
            lines,
        })
    }

    async fn fetch_logs_via_observability(
        &self,
        account_id: &str,
        script_name: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<String>> {
        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/observability/telemetry/query",
            account_id
        );
        let body = serde_json::json!({
            "queryId": "workers-observability",
            "parameters": {
                "datasets": ["cloudflare-workers", "otel"],
                "filters": [{
                    "key": "$metadata.service",
                    "type": "string",
                    "value": script_name,
                    "operation": "eq"
                }, {
                    "key": "$metadata.origin",
                    "type": "string",
                    "value": "cron",
                    "operation": "eq"
                }],
                "filterCombination": "and"
            },
            "view": "events",
            "timeframe": {
                "from": start.timestamp_millis(),
                "to": end.timestamp_millis()
            },
            "limit": 100,
            "chart": true,
            "offsetDirection": "next"
        });
        let payload = self
            .apply_cloudflare_auth(self.client.post(url))
            .json(&body)
            .send()
            .await
            .context("request cloudflare observability logs")?;
        let status = payload.status();
        let payload = if status.is_success() {
            payload
        } else {
            let body = payload
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!("cloudflare observability logs status error: {} body={}", status, body);
        }
        .json::<serde_json::Value>()
        .await
        .context("deserialize cloudflare observability logs response")?;

        let events = payload
            .get("result")
            .and_then(|v| {
                v.get("events")
                    .and_then(|events| events.get("events"))
                    .or_else(|| v.get("events"))
            })
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let payload_errors = payload
            .get("errors")
            .and_then(|v| v.as_array())
            .map(|errors| {
                errors
                    .iter()
                    .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        let expected_script = script_name.to_ascii_lowercase();
        let slot_start_ms = start.timestamp_millis();
        let slot_end_ms = end.timestamp_millis();
        let mut lines = Vec::<String>::new();
        for event in events {
            let workers = event.get("$workers");
            let script_name_value = workers
                .and_then(|w| w.get("scriptName"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !script_name_value.is_empty()
                && script_name_value != expected_script
                && !script_name_value.contains(expected_script.as_str())
                && !expected_script.contains(script_name_value.as_str())
            {
                continue;
            }
            let event_type = workers
                .and_then(|w| w.get("eventType"))
                .and_then(|v| v.as_str())
                .unwrap_or("event")
                .to_ascii_lowercase();
            let metadata_origin = event
                .get("$metadata")
                .and_then(|m| m.get("origin"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if event_type != "cron"
                && event_type != "scheduled"
                && metadata_origin != "cron"
                && metadata_origin != "scheduled"
            {
                continue;
            }

            let scheduled_time_ms = workers
                .and_then(|w| w.get("event"))
                .and_then(|e| e.get("scheduledTime"))
                .and_then(|v| v.as_i64());
            if let Some(scheduled_ms) = scheduled_time_ms {
                if scheduled_ms < slot_start_ms || scheduled_ms >= slot_end_ms {
                    continue;
                }
            } else {
                let event_ts_ms = event.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
                if event_ts_ms < slot_start_ms || event_ts_ms >= slot_end_ms {
                    continue;
                }
            }

            let ts = event
                .get("timestamp")
                .and_then(|v| v.as_i64())
                .and_then(DateTime::<Utc>::from_timestamp_millis)
                .map(|d| d.to_rfc3339())
                .unwrap_or_else(|| "-".to_string());
            let outcome = workers
                .and_then(|w| w.get("outcome"))
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let metadata_level = event
                .get("$metadata")
                .and_then(|m| m.get("level"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let message = event
                .get("message")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    event
                        .get("$metadata")
                        .and_then(|m| m.get("error"))
                        .and_then(|v| v.as_str())
                })
                .or_else(|| {
                    event
                        .get("$metadata")
                        .and_then(|m| m.get("message"))
                        .and_then(|v| v.as_str())
                })
                .or_else(|| {
                    event
                        .get("logs")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.first())
                        .and_then(|first| first.get("message"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("");
            let effective_outcome = if metadata_level == "error"
                || message.to_ascii_lowercase().contains("failed")
                || message.to_ascii_lowercase().contains("error")
            {
                "failed"
            } else {
                outcome
            };
            if message.is_empty() {
                lines.push(format!(
                    "{ts} [{event_type}] outcome={effective_outcome} (raw={outcome})"
                ));
            } else {
                lines.push(format!(
                    "{ts} [{event_type}] outcome={effective_outcome} (raw={outcome}) - {message}"
                ));
            }
        }
        lines.sort();
        if lines.is_empty() {
            if payload_errors.is_empty() {
                anyhow::bail!("no observability events for selected slot");
            } else {
                anyhow::bail!(
                    "no observability events for selected slot (errors: {})",
                    payload_errors
                );
            }
        }
        Ok(lines)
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
            db_markers: HashMap::new(),
            accounts_count,
            fetched_rows: invocations.len(),
            script_matched_rows,
            timestamp_rows,
            sample_script_names,
            graphql_errors,
            source: "graphql_scheduled".to_string(),
        })
    }

    async fn fetch_db_markers_via_observability(
        &self,
        account_id: &str,
        script_name: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        interval_minutes: i64,
    ) -> Result<HashMap<String, Vec<(DateTime<Utc>, RunStatus)>>> {
        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/observability/telemetry/query",
            account_id
        );
        let body = serde_json::json!({
            "queryId": "workers-observability",
            "parameters": {
                "datasets": ["cloudflare-workers", "otel"],
                "filters": [{
                    "key": "$metadata.service",
                    "type": "string",
                    "value": script_name,
                    "operation": "eq"
                }, {
                    "key": "$metadata.origin",
                    "type": "string",
                    "value": "cron",
                    "operation": "eq"
                }],
                "filterCombination": "and"
            },
            "view": "events",
            "timeframe": {
                "from": start.timestamp_millis(),
                "to": end.timestamp_millis()
            },
            "limit": 500,
            "chart": false,
            "offsetDirection": "next"
        });
        let payload = self
            .apply_cloudflare_auth(self.client.post(url))
            .json(&body)
            .send()
            .await
            .context("request cloudflare observability db markers")?;
        let status = payload.status();
        let payload = if status.is_success() {
            payload
        } else {
            let body = payload
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!(
                "cloudflare observability db markers status error: {} body={}",
                status,
                body
            );
        }
        .json::<serde_json::Value>()
        .await
        .context("deserialize cloudflare observability db markers response")?;
        let events = payload
            .get("result")
            .and_then(|v| {
                v.get("events")
                    .and_then(|events| events.get("events"))
                    .or_else(|| v.get("events"))
            })
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = HashMap::<String, Vec<(DateTime<Utc>, RunStatus)>>::new();
        for event in events {
            let message = event
                .get("message")
                .and_then(|v| v.as_str())
                .or_else(|| event.get("$metadata").and_then(|m| m.get("message")).and_then(|v| v.as_str()))
                .unwrap_or("");
            let Some(db_id) = Self::extract_db_run_field(message, "db_id") else {
                continue;
            };
            let status_raw = Self::extract_db_run_field(message, "status").unwrap_or_else(|| "unknown".to_string());
            let run_status = if status_raw.eq_ignore_ascii_case("failed") {
                RunStatus::Failed
            } else if status_raw.eq_ignore_ascii_case("success") {
                RunStatus::Success
            } else {
                RunStatus::Unknown
            };
            let slot_epoch_ms = event
                .get("$workers")
                .and_then(|w| w.get("event"))
                .and_then(|e| e.get("scheduledTime"))
                .and_then(|v| v.as_i64())
                .or_else(|| Self::extract_db_run_field(message, "slot_epoch_ms").and_then(|v| v.parse::<i64>().ok()))
                .or_else(|| event.get("timestamp").and_then(|v| v.as_i64()))
                .map(|ts| Self::floor_epoch_ms_to_slot(ts, interval_minutes));
            let Some(slot_epoch_ms) = slot_epoch_ms else {
                continue;
            };
            let Some(slot_ts) = DateTime::<Utc>::from_timestamp_millis(slot_epoch_ms) else {
                continue;
            };
            out.entry(db_id).or_default().push((slot_ts, run_status));
        }
        for entries in out.values_mut() {
            entries.sort_by_key(|(ts, _)| *ts);
        }
        Ok(out)
    }

    fn extract_db_run_field(message: &str, field: &str) -> Option<String> {
        if !message.starts_with("AIC_DB_RUN ") {
            return None;
        }
        let needle = format!("{field}=");
        let token = message
            .split_whitespace()
            .find(|part| part.starts_with(needle.as_str()))?;
        Some(token.trim_start_matches(needle.as_str()).to_string())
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

    async fn fetch_failed_slots_via_observability(
        &self,
        account_id: &str,
        script_name: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        interval_minutes: i64,
    ) -> Result<HashSet<i64>> {
        let url = format!(
            "https://api.cloudflare.com/client/v4/accounts/{}/workers/observability/telemetry/query",
            account_id
        );
        let body = serde_json::json!({
            "queryId": "workers-observability",
            "parameters": {
                "datasets": ["cloudflare-workers", "otel"],
                "filters": [{
                    "key": "$metadata.service",
                    "type": "string",
                    "value": script_name,
                    "operation": "eq"
                }, {
                    "key": "$metadata.origin",
                    "type": "string",
                    "value": "cron",
                    "operation": "eq"
                }, {
                    "key": "$metadata.level",
                    "type": "string",
                    "value": "error",
                    "operation": "eq"
                }],
                "filterCombination": "and"
            },
            "view": "events",
            "timeframe": {
                "from": start.timestamp_millis(),
                "to": end.timestamp_millis()
            },
            "limit": 200,
            "chart": false,
            "offsetDirection": "next"
        });
        let payload = self
            .apply_cloudflare_auth(self.client.post(url))
            .json(&body)
            .send()
            .await
            .context("request cloudflare observability failed slots")?;
        let status = payload.status();
        let payload = if status.is_success() {
            payload
        } else {
            let body = payload
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());
            anyhow::bail!(
                "cloudflare observability failed slots status error: {} body={}",
                status,
                body
            );
        }
        .json::<serde_json::Value>()
        .await
        .context("deserialize cloudflare observability failed slots response")?;
        let events = payload
            .get("result")
            .and_then(|v| {
                v.get("events")
                    .and_then(|events| events.get("events"))
                    .or_else(|| v.get("events"))
            })
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut failed_slots = HashSet::<i64>::new();
        for event in events {
            let scheduled_ms = event
                .get("$workers")
                .and_then(|w| w.get("event"))
                .and_then(|e| e.get("scheduledTime"))
                .and_then(|v| v.as_i64())
                .or_else(|| event.get("timestamp").and_then(|v| v.as_i64()));
            let Some(ts_ms) = scheduled_ms else {
                continue;
            };
            failed_slots.insert(Self::floor_epoch_ms_to_slot(ts_ms, interval_minutes));
        }
        Ok(failed_slots)
    }

    fn floor_epoch_ms_to_slot(ts_ms: i64, interval_minutes: i64) -> i64 {
        let interval_ms = interval_minutes.max(1) * 60 * 1000;
        ts_ms - ts_ms.rem_euclid(interval_ms)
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
