use crate::error::AICSchedulerError;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct SchedulerConfig {
    pub database_ids: Vec<String>,
    pub ignore_audit_user_email: Option<String>,
}

pub async fn load_config(path: &Path) -> Result<SchedulerConfig, AICSchedulerError> {
    let contents = tokio::fs::read(path)
        .await
        .map_err(|_| AICSchedulerError::ConfigNotFound {
            path: path.to_str().unwrap().to_string(),
        })?;
    serde_yaml::from_slice(&contents)
        .map_err(|err| AICSchedulerError::ConfigInvalid(err.to_string()))
}
