mod external_calculations;
mod utils;

use crate::external_calculations::ExternalCalculationRunner;
use activity_info_sdk::apis::{configuration::Configuration, ApiClient};
use anyhow::Result;
use dotenvy::dotenv;
use std::sync::Arc;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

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

    tracing::info!("aic is starting...");

    // Construct the ActivityInfo client with the API_TOKEN environment variable
    let mut api_config = Configuration::default();
    api_config.bearer_access_token =
        Some(std::env::var("API_TOKEN").expect("Missing API_TOKEN env var"));
    let client = Arc::new(ApiClient::new(Arc::new(api_config)));

    // Instantiate a new runner with a given database ID, and run the pipeline
    let mut runner = ExternalCalculationRunner::new("cfvz98mmnwznfw813ze", client).await?;
    runner.run().await?;

    Ok(())
}
