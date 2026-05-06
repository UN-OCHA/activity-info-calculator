use std::fmt::{Display, Formatter};

/// Error type for `aic_scheduler`.
///
/// The scheduler is a small orchestration binary; errors are designed to be:
/// - easy to log as strings
/// - easy to bubble up across async boundaries
/// - easy for a non-Rust reader to interpret from logs
#[derive(Debug, Clone, PartialEq)]
pub enum AICSchedulerError {
    /// Config path did not exist or was not readable.
    ConfigNotFound { path: String },
    /// Config file was found but could not be parsed as YAML.
    ConfigInvalid(String),
    /// SQLite DB file could not be opened.
    DBPathInvalid { path: String, error: String },
    /// Creating tables / indexes failed.
    DBMigrationFailed(String),
    /// Any SQLite query/statement failed.
    DBQueryFailed(String),
    /// Any ActivityInfo API call failed.
    ActivityInfoQueryFailed(String),
    /// Spawning or interacting with the child `aic` process failed.
    ProcessExecutionFailed(String),
    /// One or more required environment variables are missing.
    MissingEnvironmentVariables(Vec<String>),
    /// Writing generated systemd files failed.
    SystemdWriteFailed(String),
    /// A system command (for example, `systemctl`) failed.
    SystemCommandFailed(String),
}

impl Display for AICSchedulerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigNotFound { path } => {
                write!(f, "could not find a config file at {path}")
            }
            Self::ConfigInvalid(msg) => write!(f, "could not parse config: {}", msg),
            Self::DBPathInvalid { path, error } => {
                write!(f, "could not open a sqlite handle at {path}: {error}")
            }
            Self::DBMigrationFailed(msg) => write!(f, "sqlite migration failed: {}", msg),
            Self::DBQueryFailed(msg) => write!(f, "sqlite query failed: {}", msg),
            Self::ActivityInfoQueryFailed(msg) => write!(f, "activity info query failed: {}", msg),
            Self::ProcessExecutionFailed(msg) => write!(f, "process execution failed: {}", msg),
            Self::MissingEnvironmentVariables(vars) => write!(
                f,
                "missing required environment variable(s): {}",
                vars.join(", ")
            ),
            Self::SystemdWriteFailed(msg) => write!(f, "systemd file write failed: {}", msg),
            Self::SystemCommandFailed(msg) => write!(f, "system command failed: {}", msg),
        }
    }
}

impl std::error::Error for AICSchedulerError {}
