//! CLI entrypoint: load `API_TOKEN`, build a [`ReqwestTransport`], run [`ExternalCalculationRunner`]
//! for each database id argument.

use aic_core::{ExternalCalculationRunner, ReqwestTransport};
use anyhow::Result;
use clap::Parser;
use dotenvy::dotenv;
use openapi_activityinfo::apis::{configuration::Configuration, ApiClient};
use serde::Serialize;
use std::sync::Arc;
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
}

#[derive(Debug, Serialize)]
struct EnqueuedJobOutput<'a> {
    db_id: &'a str,
    job_id: &'a str,
}

/// Parses flags and database ids, processes them in order, exiting with code 2 when none are given.
#[tokio::main]
async fn main() -> Result<()> {
    // Load variables from .env into std::env
    dotenv().ok();

    // Set up logging, filtering logs with level INFO or above by default
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(filter)
        .init();

    // Parse arguments from the command line input
    let args = Args::parse();

    if args.db_ids.is_empty() {
        eprintln!("usage: aic <database_id>...");
        eprintln!("  Run external calculations for each ActivityInfo database, in order.");
        std::process::exit(2);
    }

    tracing::info!("aic is starting for {} database(s)", args.db_ids.len());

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
        tracing::info!("processing database {}", db_id);
        let mut runner = ExternalCalculationRunner::new(db_id.as_str(), transport.clone()).await?;
        let run_result = runner.run(args.init_calcorder).await?;
        if !run_result.enqueued_job_ids.is_empty() {
            tracing::info!(
                "enqueued {} batch job(s) for {}: {}",
                run_result.enqueued_job_ids.len(),
                db_id,
                run_result.enqueued_job_ids.join(",")
            );
            for job_id in &run_result.enqueued_job_ids {
                let output = EnqueuedJobOutput {
                    db_id: db_id.as_str(),
                    job_id: job_id.as_str(),
                };
                println!("{}", serde_json::to_string(&output)?);
            }
        }
    }

    Ok(())
}
