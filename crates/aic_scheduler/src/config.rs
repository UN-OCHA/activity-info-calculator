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
    ///
    /// Supports both legacy string entries and object entries with per-db overrides:
    ///
    /// ```yaml
    /// database_ids:
    ///   - c3p1jt8mo70ray418j7
    ///   - id: c3p1jt8mo70ray418j7
    ///     max_repeat: 3
    /// ```
    pub database_ids: Vec<DatabaseConfigEntry>,
    /// When set, audit events by this email are ignored (to prevent self-triggering loops).
    pub ignore_audit_user_email: Option<String>,
    /// Global maximum for calculator-only repeat propagation.
    pub max_repeat: Option<usize>,
}

/// A normalized database configuration resolved from YAML.
#[derive(Debug, Clone)]
pub struct ScheduledDatabase {
    pub id: String,
    pub max_repeat: Option<usize>,
}

/// A database config entry: either a plain database id string or an object with overrides.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum DatabaseConfigEntry {
    Id(String),
    Detailed {
        id: String,
        #[serde(default)]
        max_repeat: Option<usize>,
    },
}

impl SchedulerConfig {
    /// Returns normalized per-db records for scheduling.
    pub fn scheduled_databases(&self) -> Vec<ScheduledDatabase> {
        self.database_ids
            .iter()
            .map(|entry| match entry {
                DatabaseConfigEntry::Id(id) => ScheduledDatabase {
                    id: id.clone(),
                    max_repeat: None,
                },
                DatabaseConfigEntry::Detailed { id, max_repeat } => ScheduledDatabase {
                    id: id.clone(),
                    max_repeat: *max_repeat,
                },
            })
            .collect()
    }
}

/// Loads and parses a scheduler YAML config file.
///
/// Returns a typed [`SchedulerConfig`] or an [`AICSchedulerError`] with a human-readable message.
pub async fn load_config(path: &Path) -> Result<SchedulerConfig, AICSchedulerError> {
    let contents = tokio::fs::read(path)
        .await
        .map_err(|e| AICSchedulerError::ConfigNotFound(e))?;
    serde_yaml::from_slice(&contents).map_err(|err| AICSchedulerError::ConfigInvalid(err))
}
