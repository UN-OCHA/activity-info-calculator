//! Cloudflare Worker: cron-driven ActivityInfo external calculation runs.

mod activityinfo;

use activityinfo::WorkerFetchTransport;
use aic_core::ExternalCalculationRunner;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::Arc;
use worker::{console_error, event, Env, Method, Request, Response, Result as WorkerResult, ScheduledEvent, ScheduleContext};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RunStatus {
    Success,
    Failed,
    Pending,
    Unknown,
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

#[derive(Debug, Deserialize)]
struct SnapshotQuery {
    limit: Option<usize>,
}

static REGISTERED_DATABASES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUN_HISTORY: Mutex<Vec<RunRecord>> = Mutex::new(Vec::new());
const SCHEDULER_KV_BINDING: &str = "SCHEDULER_STATE";
const SCHEDULER_CONFIG_KEY: &str = "config";
const GLOBAL_EXECUTION_ROW_ID: &str = "__cloudflare_worker_executions__";

/// Default ActivityInfo REST root when `ACTIVITYINFO_BASE_PATH` is unset.
fn default_base_path() -> String {
    "https://www.activityinfo.org/resources".to_string()
}

fn current_slot_epoch_ms() -> i64 {
    let now_ms = js_sys::Date::now() as i64;
    let slot_ms = 5 * 60 * 1000;
    now_ms - (now_ms % slot_ms)
}

fn configured_database_ids(env: &Env) -> anyhow::Result<Vec<String>> {
    let registered = REGISTERED_DATABASES
        .lock()
        .expect("registered db list mutex poisoned")
        .clone();
    if !registered.is_empty() {
        return Ok(registered);
    }

    let from_secret = env.secret("DATABASE_IDS")?.to_string();
    Ok(from_secret
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}

fn scheduler_config(env: &Env) -> anyhow::Result<SchedulerConfig> {
    Ok(SchedulerConfig {
        database_ids: configured_database_ids(env)?,
    })
}

async fn hydrate_scheduler_config_from_kv(env: &Env) -> anyhow::Result<()> {
    let kv = match env.kv(SCHEDULER_KV_BINDING) {
        Ok(kv) => kv,
        Err(_) => return Ok(()),
    };
    let persisted = kv.get(SCHEDULER_CONFIG_KEY).json::<SchedulerConfig>().await?;
    if let Some(config) = persisted {
        let mut registered = REGISTERED_DATABASES
            .lock()
            .expect("registered db list mutex poisoned");
        *registered = config.database_ids;
    }
    Ok(())
}

async fn persist_scheduler_config_to_kv(env: &Env, config: &SchedulerConfig) -> anyhow::Result<()> {
    let kv = match env.kv(SCHEDULER_KV_BINDING) {
        Ok(kv) => kv,
        Err(_) => return Ok(()),
    };
    let serialized = serde_json::to_string(config)?;
    kv.put(SCHEDULER_CONFIG_KEY, serialized)?.execute().await?;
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
async fn run_scheduled(env: &Env) -> anyhow::Result<()> {
    hydrate_scheduler_config_from_kv(env).await?;
    let token = env.secret("API_TOKEN")?.to_string();
    let base_path = match env.var("ACTIVITYINFO_BASE_PATH") {
        Ok(v) => v.to_string(),
        Err(_) => default_base_path(),
    };

    let transport = Arc::new(WorkerFetchTransport::new(base_path, token));
    let db_ids = configured_database_ids(env)?;

    let mut per_database = HashMap::new();
    if db_ids.is_empty() {
        per_database.insert(GLOBAL_EXECUTION_ROW_ID.to_string(), RunStatus::Success);
        append_run_record(per_database);
        return Ok(());
    }

    for db_id in &db_ids {
        let mut runner = ExternalCalculationRunner::new(db_id.as_str(), transport.clone())
            .await
            .with_context(|| format!("init runner for database {db_id}"))?;
        let result = runner
            .run()
            .await
            .with_context(|| format!("run pipeline for database {db_id}"));
        match result {
            Ok(()) => {
                per_database.insert(db_id.clone(), RunStatus::Success);
            }
            Err(err) => {
                console_error!("database {} failed: {err:?}", db_id);
                per_database.insert(db_id.clone(), RunStatus::Failed);
            }
        }
    }

    per_database.insert(GLOBAL_EXECUTION_ROW_ID.to_string(), RunStatus::Success);
    append_run_record(per_database);
    Ok(())
}

fn append_run_record(per_database: HashMap<String, RunStatus>) {
    let mut runs = RUN_HISTORY.lock().expect("run history mutex poisoned");
    runs.push(RunRecord {
        slot_epoch_ms: current_slot_epoch_ms(),
        per_database,
    });
    if runs.len() > 1024 {
        let trim = runs.len() - 1024;
        runs.drain(0..trim);
    }
}

/// Minimal HTTP surface so the Worker responds on `workers.dev`; real work runs on the cron schedule.
#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: worker::Context) -> WorkerResult<Response> {
    hydrate_scheduler_config_from_kv(&env)
        .await
        .map_err(|err| worker::Error::RustError(err.to_string()))?;
    let path = req.path();
    let method = req.method();

    if path == "/api/scheduler/snapshot" && method == Method::Get {
        if !is_authorized(&req, &env) {
            return Response::error("unauthorized", 401);
        }

        let query = req.url()?.query().unwrap_or_default().to_string();
        let query: SnapshotQuery = serde_urlencoded::from_str(query.as_str()).unwrap_or(SnapshotQuery { limit: None });
        let limit = query.limit.unwrap_or(24).max(1);
        let config = scheduler_config(&env).map_err(|err| worker::Error::RustError(err.to_string()))?;
        let runs_guard = RUN_HISTORY.lock().expect("run history mutex poisoned");
        let mut runs = runs_guard.clone();
        if runs.len() > limit {
            runs = runs.split_off(runs.len() - limit);
        }
        let snapshot = SchedulerSnapshot { config, runs };
        return Response::from_json(&snapshot);
    }

    if path == "/api/scheduler/config" && method == Method::Put {
        if !is_authorized(&req, &env) {
            return Response::error("unauthorized", 401);
        }
        let body: SchedulerConfig = req.json().await?;
        let mut dedup = body.database_ids;
        dedup.sort();
        dedup.dedup();
        {
            let mut registered = REGISTERED_DATABASES
                .lock()
                .expect("registered db list mutex poisoned");
            *registered = dedup.clone();
        }
        let updated = SchedulerConfig {
            database_ids: dedup,
        };
        persist_scheduler_config_to_kv(&env, &updated)
            .await
            .map_err(|err| worker::Error::RustError(err.to_string()))?;
        return Response::from_json(&updated);
    }

    if path == "/api/scheduler/config" && method == Method::Get {
        if !is_authorized(&req, &env) {
            return Response::error("unauthorized", 401);
        }
        let config = scheduler_config(&env).map_err(|err| worker::Error::RustError(err.to_string()))?;
        return Response::from_json(&config);
    }

    Response::ok("aic-cfw scheduler API: /api/scheduler/snapshot, /api/scheduler/config")
}

/// Cron entrypoint: runs the calculation pipeline; logs failures with [`console_error`].
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Err(err) = run_scheduled(&env).await {
        console_error!("aic_cfw scheduled job failed: {err:?}");
        let mut failed = HashMap::new();
        failed.insert(GLOBAL_EXECUTION_ROW_ID.to_string(), RunStatus::Failed);
        append_run_record(failed);
    }
}
