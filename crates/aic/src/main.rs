//! CLI entrypoint: load `API_TOKEN`, build a [`ReqwestTransport`], run [`ExternalCalculationRunner`]
//! for each database id argument.

use aic_core::{ExternalCalculationRunner, ReqwestTransport};
use openapi_activityinfo::apis::{configuration::Configuration, ApiClient};
use anyhow::Result;
use dotenvy::dotenv;
use std::sync::Arc;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

/// Parses database ids from argv, processes them in order, exiting with code 2 when none are given.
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

    let db_ids: Vec<String> = std::env::args().skip(1).collect();
    if db_ids.is_empty() {
        eprintln!("usage: aic <database_id>...");
        eprintln!("  Run external calculations for each ActivityInfo database, in order.");
        std::process::exit(2);
    }

    tracing::info!(
        "aic is starting for {} database(s)",
        db_ids.len()
    );

    // Construct the ActivityInfo client with the API_TOKEN environment variable
    let mut api_config = Configuration::default();
    api_config.bearer_access_token =
        Some(std::env::var("API_TOKEN").expect("Missing API_TOKEN env var"));
    let api_config = Arc::new(api_config);
    let transport = Arc::new(ReqwestTransport::new(
        Arc::new(ApiClient::new(api_config.clone())),
        api_config,
    ));

    for db_id in &db_ids {
        tracing::info!("processing database {}", db_id);
        let mut runner = ExternalCalculationRunner::new(db_id.as_str(), transport.clone()).await?;
        runner.run().await?;
    }

    Ok(())
}
