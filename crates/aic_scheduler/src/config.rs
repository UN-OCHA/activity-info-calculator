use crate::error::AICSchedulerError;
use serde::Deserialize;
use std::path::Path;

/// Scheduler configuration loaded from YAML.
///
/// This is kept intentionally small: it lists which database ids to evaluate, plus a small number
/// of knobs that affect scheduling semantics.
#[derive(Debug, Deserialize)]
pub struct SchedulerConfig {
    /// ActivityInfo database ids to evaluate in this scheduler run.
    pub database_ids: Vec<String>,
    /// When set, audit events by this email are ignored (to prevent self-triggering loops).
    pub ignore_audit_user_email: Option<String>,
}

/// Loads and parses a scheduler YAML config file.
///
/// Returns a typed [`SchedulerConfig`] or an [`AICSchedulerError`] with a human-readable message.
pub async fn load_config(path: &Path) -> Result<SchedulerConfig, AICSchedulerError> {
    let contents = tokio::fs::read(path)
        .await
        .map_err(|_| AICSchedulerError::ConfigNotFound {
            path: path.to_str().unwrap().to_string(),
        })?;
    serde_yaml::from_slice(&contents)
        .map_err(|err| AICSchedulerError::ConfigInvalid(err.to_string()))
}
