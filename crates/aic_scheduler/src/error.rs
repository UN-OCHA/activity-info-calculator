use std::error::Error;
use std::fmt::{Display, Formatter};

/// Error type for `aic_scheduler`.
///
/// The scheduler is a small orchestration binary; errors are designed to be:
/// - easy to log as strings
/// - easy to bubble up across async boundaries
/// - easy for a non-Rust reader to interpret from logs
#[derive(Debug)]
pub enum AICSchedulerError {
    /// Config path did not exist or was not readable.
    ConfigNotFound(std::io::Error),
    /// Config file was found but could not be parsed as YAML.
    ConfigInvalid(serde_yaml::Error),
    /// SQLite DB file could not be opened.
    DBPathInvalid(rusqlite::Error),
    /// Creating tables / indexes failed.
    DBMigrationFailed(rusqlite::Error),
    /// Any SQLite query/statement failed.
    DBQueryFailed(rusqlite::Error),
    /// Any ActivityInfo API call failed.
    ActivityInfoQueryFailed(Box<dyn Error>),
    /// Spawning or interacting with the child `aic` process failed.
    ProcessExecutionFailed(std::io::Error),
    /// One or more required environment variables are missing.
    MissingEnvironmentVariables(Vec<String>),
    /// Writing generated systemd files failed.
    SystemdWriteFailed(std::io::Error),
    /// A system command (for example, `systemctl`) failed.
    SystemCommandFailed(std::io::Error),
}

impl Display for AICSchedulerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigNotFound(err) => {
                write!(f, "could not find a config file: {err}")
            }
            Self::ConfigInvalid(err) => write!(f, "could not parse config: {}", err),
            Self::DBPathInvalid(err) => {
                write!(f, "could not open a sqlite handle: {err}")
            }
            Self::DBMigrationFailed(err) => write!(f, "sqlite migration failed: {}", err),
            Self::DBQueryFailed(err) => write!(f, "sqlite query failed: {}", err),
            Self::ActivityInfoQueryFailed(err) => {
                write!(f, "activity info query failed: {}", err.as_ref())
            }
            Self::ProcessExecutionFailed(err) => write!(f, "process execution failed: {}", err),
            Self::MissingEnvironmentVariables(vars) => write!(
                f,
                "missing required environment variable(s): {}",
                vars.join(", ")
            ),
            Self::SystemdWriteFailed(err) => write!(f, "systemd file write failed: {}", err),
            Self::SystemCommandFailed(err) => write!(f, "system command failed: {}", err),
        }
    }
}

impl Error for AICSchedulerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            AICSchedulerError::ConfigNotFound(e) => Some(e),
            AICSchedulerError::ConfigInvalid(e) => Some(e),
            AICSchedulerError::DBPathInvalid(e) => Some(e),
            AICSchedulerError::DBMigrationFailed(e) => Some(e),
            AICSchedulerError::DBQueryFailed(e) => Some(e),
            AICSchedulerError::ActivityInfoQueryFailed(e) => Some(e.as_ref()),
            AICSchedulerError::ProcessExecutionFailed(e) => Some(e),
            AICSchedulerError::MissingEnvironmentVariables(_) => None,
            AICSchedulerError::SystemdWriteFailed(e) => Some(e),
            AICSchedulerError::SystemCommandFailed(e) => Some(e),
        }
    }
}
