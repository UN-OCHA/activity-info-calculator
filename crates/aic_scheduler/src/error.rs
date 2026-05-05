use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq)]
pub enum AICSchedulerError {
    ConfigNotFound { path: String },
    ConfigInvalid(String),
    DBPathInvalid { path: String, error: String },
    DBMigrationFailed(String),
    DBQueryFailed(String),
    ActivityInfoQueryFailed(String),
    ProcessExecutionFailed(String),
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
        }
    }
}

impl std::error::Error for AICSchedulerError {}
