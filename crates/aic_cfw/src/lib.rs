//! Cloudflare Worker: stateless cron-driven ActivityInfo external calculation runs.

mod activityinfo;

use activityinfo::WorkerFetchTransport;
use aic_core::ExternalCalculationRunner;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use worker::{console_error, console_log, event, Env, Method, Request, Response, Result as WorkerResult, ScheduledEvent, ScheduleContext};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RunStatus {
    Success,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SchedulerConfig {
    database_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunRecord {
    slot_epoch_ms: i64,
    per_database: HashMap<String, RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SchedulerSnapshot {
    config: SchedulerConfig,
    runs: Vec<RunRecord>,
}

const SCHEDULER_KV_BINDING: &str = "SCHEDULER_STATE";
const SCHEDULER_CONFIG_KEY: &str = "config";

/// Default ActivityInfo REST root when `ACTIVITYINFO_BASE_PATH` is unset.
fn default_base_path() -> String {
    "https://www.activityinfo.org/resources".to_string()
}

async fn get_config(env: &Env) -> Result<SchedulerConfig> {
    let kv = env.kv(SCHEDULER_KV_BINDING).context("missing KV binding")?;
    match kv.get(SCHEDULER_CONFIG_KEY).json::<SchedulerConfig>().await? {
        Some(config) => Ok(config),
        None => Ok(SchedulerConfig { database_ids: vec![] }),
    }
}

async fn put_config(env: &Env, config: &SchedulerConfig) -> Result<()> {
    let kv = env.kv(SCHEDULER_KV_BINDING).context("missing KV binding")?;
    kv.put(SCHEDULER_CONFIG_KEY, config)?.execute().await?;
    Ok(())
}

fn is_authorized(req: &Request, env: &Env) -> bool {
    let expected = match env.secret("SCHEDULER_ADMIN_TOKEN") {
        Ok(value) => value.to_string(),
        Err(_) => return false,
    };
    let provided = match req.headers().get("x-admin-token") {
        Ok(Some(token)) => token,
        _ => return false,
    };
    provided == expected
}

/// Reads secrets `API_TOKEN` and configured database ids, then runs [`ExternalCalculationRunner`] for each id.
async fn run_scheduled(env: &Env) -> Result<()> {
    let config = get_config(env).await?;
    if config.database_ids.is_empty() {
        console_log!("no databases configured; skipping run.");
        return Ok(());
    }

    let token = env.secret("API_TOKEN")?.to_string();
    let base_path = env.var("ACTIVITYINFO_BASE_PATH").map(|v| v.to_string()).unwrap_or_else(|_| default_base_path());
    let transport = Arc::new(WorkerFetchTransport::new(base_path, token));

    let mut failures = Vec::new();
    for db_id in &config.database_ids {
        let mut runner = ExternalCalculationRunner::new(db_id, transport.clone())
            .await
            .with_context(|| format!("init runner for database {db_id}"))?;
        
        match runner.run().await {
            Ok(()) => {
                console_log!("AIC_DB_RUN db_id={} status=success", db_id);
            }
            Err(err) => {
                console_error!("database {} failed: {err:?}", db_id);
                console_log!("AIC_DB_RUN db_id={} status=failed detail={}", db_id, err);
                failures.push(format!("{db_id}: {err}"));
            }
        }
    }

    if !failures.is_empty() {
        anyhow::bail!("{} database run(s) failed: {}", failures.len(), failures.join(" | "));
    }
    Ok(())
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: worker::Context) -> WorkerResult<Response> {
    let path = req.path();
    let method = req.method();

    if path == "/api/scheduler/snapshot" && method == Method::Get {
        if !is_authorized(&req, &env) { return Response::error("unauthorized", 401); }
        let config = get_config(&env).await.map_err(|e| worker::Error::from(e.to_string()))?;
        return Response::from_json(&SchedulerSnapshot { config, runs: vec![] });
    }

    if path == "/api/scheduler/config" {
        if !is_authorized(&req, &env) { return Response::error("unauthorized", 401); }
        match method {
            Method::Get => {
                let config = get_config(&env).await.map_err(|e| worker::Error::from(e.to_string()))?;
                return Response::from_json(&config);
            }
            Method::Put => {
                let mut config: SchedulerConfig = req.json().await?;
                config.database_ids.sort();
                config.database_ids.dedup();
                put_config(&env, &config).await.map_err(|e| worker::Error::from(e.to_string()))?;
                return Response::from_json(&config);
            }
            _ => {}
        }
    }

    Response::ok("aic-cfw scheduler API: /api/scheduler/snapshot, /api/scheduler/config")
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Err(err) = run_scheduled(&env).await {
        console_error!("aic_cfw scheduled job failed: {err:?}");
    }
}
