//! Cloudflare Worker: cron-driven ActivityInfo external calculation runs.

mod activityinfo;

use activityinfo::WorkerFetchTransport;
use aic_core::ExternalCalculationRunner;
use anyhow::Context;
use std::sync::Arc;
use worker::{console_error, event, Env, Request, Response, Result as WorkerResult, ScheduledEvent, ScheduleContext};

/// Default ActivityInfo REST root when `ACTIVITYINFO_BASE_PATH` is unset.
fn default_base_path() -> String {
    "https://www.activityinfo.org/resources".to_string()
}

/// Reads secrets `API_TOKEN` and `DATABASE_IDS`, then runs [`ExternalCalculationRunner`] for each id.
async fn run_scheduled(env: &Env) -> anyhow::Result<()> {
    let token = env.secret("API_TOKEN")?.to_string();
    let databases = env.secret("DATABASE_IDS")?.to_string();
    let base_path = match env.var("ACTIVITYINFO_BASE_PATH") {
        Ok(v) => v.to_string(),
        Err(_) => default_base_path(),
    };

    let transport = Arc::new(WorkerFetchTransport::new(base_path, token));
    let db_ids: Vec<String> = databases
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    anyhow::ensure!(!db_ids.is_empty(), "DATABASE_IDS secret is empty");

    for db_id in &db_ids {
        let mut runner = ExternalCalculationRunner::new(db_id.as_str(), transport.clone())
            .await
            .with_context(|| format!("init runner for database {db_id}"))?;
        runner
            .run()
            .await
            .with_context(|| format!("run pipeline for database {db_id}"))?;
    }
    Ok(())
}

/// Minimal HTTP surface so the Worker responds on `workers.dev`; real work runs on the cron schedule.
#[event(fetch)]
async fn fetch(_req: Request, _env: Env, _ctx: worker::Context) -> WorkerResult<Response> {
    Response::ok(
        "aic-cfw: cron-only worker. Set secrets API_TOKEN + DATABASE_IDS (comma-separated ids).",
    )
}

/// Cron entrypoint: runs the calculation pipeline; logs failures with [`console_error`].
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Err(err) = run_scheduled(&env).await {
        console_error!("aic_cfw scheduled job failed: {err:?}");
    }
}
