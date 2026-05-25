//! CLI entrypoint: load `API_TOKEN`, build a [`ReqwestTransport`], run [`ExternalCalculationRunner`]
//! for each database id argument.

use aic_core::{ExternalCalculationRunOptions, ExternalCalculationRunner, ReqwestTransport};
use anyhow::Result;
use clap::{Parser, ValueEnum};
use dotenvy::dotenv;
use openapi_activityinfo::apis::{configuration::Configuration, ApiClient};
use serde::Serialize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{info, info_span};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

fn env_opt(var_name: &str) -> Option<String> {
    std::env::var(var_name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// ActivityInfo database IDs to process
    db_ids: Vec<String>,

    /// Calculation order index to resume calculations from
    #[arg(long, default_value_t = 0)]
    init_calcorder: usize,

    /// Wait for batch import jobs to complete before exiting
    #[arg(long, default_value_t = false)]
    wait_for_batch_jobs: bool,

    /// Preflight-compile filter/formula syntax for inactive calculation rows too
    #[arg(long, default_value_t = false)]
    check_inactive_records: bool,

    /// Log output format
    #[arg(long, value_enum, default_value_t = LogFormat::Json)]
    log_format: LogFormat,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum LogFormat {
    Json,
    Pretty,
}

#[derive(Debug, Serialize)]
struct EnqueuedJobOutput<'a> {
    db_id: &'a str,
    job_id: &'a str,
}

fn build_run_id() -> String {
    let epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("aic-{}-{}", std::process::id(), epoch_ms)
}

/// Parses flags and database ids, processes them in order, exiting with code 2 when none are given.
#[tokio::main]
async fn main() -> Result<()> {
    // Load variables from .env into std::env
    dotenv().ok();

    // Set up logging, filtering logs with level INFO or above by default
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // Parse arguments from the command line input
    let args = Args::parse();

    let fmt_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    match args.log_format {
        LogFormat::Json => tracing_subscriber::registry()
            .with(
                fmt_layer
                    .json()
                    .with_current_span(true)
                    .flatten_event(true),
            )
            .with(filter)
            .init(),
        LogFormat::Pretty => tracing_subscriber::registry()
            .with(fmt_layer.pretty())
            .with(filter)
            .init(),
    }

    if args.db_ids.is_empty() {
        eprintln!("usage: aic <database_id>...");
        eprintln!("  Run external calculations for each ActivityInfo database, in order.");
        std::process::exit(2);
    }

    let run_id = build_run_id();
    let run_span = info_span!("run", component = "aic", run_id = %run_id);
    let _run_guard = run_span.enter();
    info!(
        event = "aic.run.start",
        db_count = args.db_ids.len(),
        init_calcorder = args.init_calcorder,
        wait_for_batch_jobs = args.wait_for_batch_jobs,
        check_inactive_records = args.check_inactive_records
    );

    // Construct the ActivityInfo client with the API_TOKEN environment variable
    let mut api_config = Configuration::default();
    api_config.bearer_access_token =
        Some(std::env::var("API_TOKEN").expect("Missing API_TOKEN env var"));
    if let Some(base_url) = env_opt("AIC_BASE_URL") {
        api_config.base_path = format!("{}/resources", base_url.trim_end_matches('/'));
    }
    let api_config = Arc::new(api_config);
    let transport = Arc::new(
        ReqwestTransport::new(Arc::new(ApiClient::new(api_config.clone())), api_config)
            .with_wait_for_batch_jobs(args.wait_for_batch_jobs),
    );

    for db_id in &args.db_ids {
        let db_span = info_span!("database", db_id = %db_id);
        let _db_guard = db_span.enter();
        info!(event = "aic.db.start");
        let mut runner = ExternalCalculationRunner::new(db_id.as_str(), transport.clone()).await?;
        let run_result = runner
            .run(ExternalCalculationRunOptions {
                init_calcorder: args.init_calcorder,
                check_inactive_records: args.check_inactive_records,
            })
            .await?;
        if !run_result.enqueued_job_ids.is_empty() {
            info!(
                event = "aic.db.dispatch.enqueued_jobs",
                enqueued_jobs_count = run_result.enqueued_job_ids.len()
            );
            for job_id in &run_result.enqueued_job_ids {
                info!(event = "aic.batch.job.enqueued", job_id = %job_id);
                let output = EnqueuedJobOutput {
                    db_id: db_id.as_str(),
                    job_id: job_id.as_str(),
                };
                println!("{}", serde_json::to_string(&output)?);
            }
        } else {
            info!(event = "aic.db.dispatch.no_jobs");
        }
        info!(event = "aic.db.finish");
    }
    info!(event = "aic.run.finish");

    Ok(())
}
