use crate::config::load_config;
use crate::error::AICSchedulerError;
use aic_core::{ActivityInfoTransport, ReqwestTransport};
use clap::{Parser, ValueEnum};
use dotenvy::dotenv;
use openapi_activityinfo::apis::configuration::Configuration;
use openapi_activityinfo::apis::ApiClient;
use openapi_activityinfo::models::audit_database_request::TypeFilter;
use openapi_activityinfo::models::job_status::State;
use openapi_activityinfo::models::AuditDatabaseRequest;
use rusqlite::{Connection, OptionalExtension};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tracing::{error, info, info_span, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

mod config;
mod error;

const DEFAULT_IGNORE_AUDIT_USER_EMAIL: &str = "dbowner@hpc.tools";

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Path of the configuration file
    #[arg(short, long, default_value = "./config.yaml")]
    config_path: String,

    /// Path of the sqlite db file
    #[arg(short, long, default_value = "./aic.db")]
    db_path: String,

    /// Path to the aic executable
    #[arg(long, default_value = "aic")]
    aic_bin: String,

    /// Log output format
    #[arg(long, value_enum, default_value_t = LogFormat::Json)]
    log_format: LogFormat,

    /// Log output format for spawned aic process
    #[arg(long, value_enum, default_value_t = LogFormat::Json)]
    aic_log_format: LogFormat,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum LogFormat {
    Json,
    Pretty,
}

impl LogFormat {
    fn as_str(self) -> &'static str {
        match self {
            LogFormat::Json => "json",
            LogFormat::Pretty => "pretty",
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct EnqueuedJobOutput {
    db_id: String,
    job_id: String,
}

fn build_run_id() -> String {
    let epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("aic-scheduler-{}-{}", std::process::id(), epoch_ms)
}

#[tokio::main]
async fn main() -> Result<(), Box<AICSchedulerError>> {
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
            .with(fmt_layer.json().with_current_span(true).flatten_event(true))
            .with(filter)
            .init(),
        LogFormat::Pretty => tracing_subscriber::registry()
            .with(fmt_layer.pretty())
            .with(filter)
            .init(),
    }
    let run_id = build_run_id();
    let run_span = info_span!("run", component = "aic_scheduler", run_id = %run_id);
    let _run_guard = run_span.enter();
    info!(
        event = "scheduler.run.start",
        config_path = %args.config_path,
        db_path = %args.db_path,
        aic_bin = %args.aic_bin,
        aic_log_format = args.aic_log_format.as_str()
    );

    // Load and parse the scheduler configuration
    let configuration = match load_config(Path::new(&args.config_path)).await {
        Ok(config) => config,
        Err(err) => {
            error!(event = "scheduler.config.load.failed", error = %err);
            std::process::exit(1);
        }
    };

    // Establish a sqlite handle to our database file
    let connection = Arc::new(Connection::open(Path::new(&args.db_path)).map_err(|err| {
        AICSchedulerError::DBPathInvalid {
            path: args.db_path.clone(),
            error: err.to_string(),
        }
    })?);

    // Run DB migrations
    run_migrations(connection.clone()).await?;

    // Construct the ActivityInfo client with the API_TOKEN environment variable
    let mut api_config = Configuration::default();
    api_config.bearer_access_token =
        Some(std::env::var("API_TOKEN").expect("Missing API_TOKEN env var"));
    if let Some(base_url) = std::env::var("AIC_BASE_URL").ok() {
        api_config.base_path = format!("{}/resources", base_url.trim_end_matches('/'));
    }
    let api_config = Arc::new(api_config);
    let transport = Arc::new(ReqwestTransport::new(
        Arc::new(ApiClient::new(api_config.clone())),
        api_config,
    ));

    // Go through every database ID to see if they need to be scheduled
    let ignore_audit_user_email = configuration
        .ignore_audit_user_email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(DEFAULT_IGNORE_AUDIT_USER_EMAIL);

    for db_id in configuration.database_ids {
        let db_span = info_span!("database", db_id = %db_id);
        let _db_guard = db_span.enter();
        let result = maybe_schedule(
            &*db_id,
            connection.clone(),
            transport.clone(),
            args.aic_bin.as_str(),
            args.aic_log_format,
            ignore_audit_user_email,
        )
        .await;
        match result {
            AICSchedulingResult::SchedulingSucceeded => {
                info!(event = "scheduler.db.scheduled");
            }
            AICSchedulingResult::SchedulingSkipped(reason) => {
                info!(event = "scheduler.db.skipped", skip_reason = %reason);
            }
            AICSchedulingResult::SchedulingFailed(err) => {
                error!(event = "scheduler.db.failed", error = %err);
            }
        }
    }
    info!(event = "scheduler.run.finish");

    Ok(())
}

#[derive(Debug)]
enum AICSchedulingResult {
    SchedulingSkipped(String),
    SchedulingSucceeded,
    SchedulingFailed(AICSchedulerError),
}

async fn maybe_schedule(
    db_id: &str,
    connection: Arc<Connection>,
    transport: Arc<dyn ActivityInfoTransport>,
    aic_bin: &str,
    aic_log_format: LogFormat,
    ignore_audit_user_email: &str,
) -> AICSchedulingResult {
    info!(event = "scheduler.db.evaluate.start", ignore_audit_user_email = %ignore_audit_user_email);
    match db_has_pending_batch_calls(db_id, connection.clone(), transport.clone()).await {
        Ok(has_pending_calls) => {
            if has_pending_calls {
                return AICSchedulingResult::SchedulingSkipped(
                    "DB still has pending batch job calls".to_string(),
                );
            }
        }
        Err(err) => return AICSchedulingResult::SchedulingFailed(err),
    }
    match db_has_recent_record_updates(
        db_id,
        connection.clone(),
        transport,
        ignore_audit_user_email,
    )
    .await
    {
        Ok(has_recent_record_updates) => {
            if !has_recent_record_updates {
                return AICSchedulingResult::SchedulingSkipped(
                    "DB has no recent record updates".to_string(),
                );
            }
        }
        Err(err) => return AICSchedulingResult::SchedulingFailed(err),
    }

    let execution_id = match insert_running_execution(db_id, connection.clone()) {
        Ok(id) => id,
        Err(err) => return AICSchedulingResult::SchedulingFailed(err),
    };
    info!(event = "scheduler.db.dispatch.start", execution_id);
    let dispatch_result =
        dispatch_aic_and_record_handles(db_id, connection.clone(), aic_bin, aic_log_format).await;
    let final_status = match &dispatch_result {
        Ok(job_count) if *job_count > 0 => "dispatched_with_jobs",
        Ok(_) => "dispatched_no_jobs",
        Err(_) => "failed",
    };
    if let Err(err) = update_execution_status(execution_id, final_status, connection.clone()) {
        return AICSchedulingResult::SchedulingFailed(err);
    }
    info!(
        event = "scheduler.db.dispatch.finish",
        execution_id, final_status
    );

    match dispatch_result {
        Ok(_) => AICSchedulingResult::SchedulingSucceeded,
        Err(err) => AICSchedulingResult::SchedulingFailed(err),
    }
}

async fn dispatch_aic_and_record_handles(
    db_id: &str,
    connection: Arc<Connection>,
    aic_bin: &str,
    aic_log_format: LogFormat,
) -> Result<usize, AICSchedulerError> {
    let mut child = Command::new(aic_bin)
        .arg(db_id)
        .arg("--log-format")
        .arg(aic_log_format.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err.to_string()))?;

    let stdout = child.stdout.take().ok_or_else(|| {
        AICSchedulerError::ProcessExecutionFailed("failed to capture aic stdout".to_string())
    })?;
    let mut lines = BufReader::new(stdout).lines();
    let mut enqueued_jobs = 0usize;

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err.to_string()))?
    {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: EnqueuedJobOutput = serde_json::from_str(trimmed).map_err(|err| {
            AICSchedulerError::ProcessExecutionFailed(format!(
                "failed to parse aic stdout JSON line `{trimmed}`: {err}"
            ))
        })?;
        if parsed.db_id != db_id {
            warn!(
                event = "scheduler.dispatch.job_id.mismatched_db",
                expected_db_id = %db_id,
                actual_db_id = %parsed.db_id,
                job_id = %parsed.job_id
            );
            continue;
        }
        let ingested_job_id = parsed.job_id.clone();
        connection
            .execute(
                r#"
                INSERT OR IGNORE INTO batch_calls (db_id, handle)
                VALUES (?1, ?2)
                "#,
                [parsed.db_id, parsed.job_id],
            )
            .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;
        info!(event = "scheduler.dispatch.job_id.ingested", job_id = %ingested_job_id);
        enqueued_jobs += 1;
    }

    let status = child
        .wait()
        .await
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err.to_string()))?;
    if status.success() {
        info!(
            event = "scheduler.dispatch.process.exited",
            exit_code = status.code(),
            enqueued_jobs_count = enqueued_jobs
        );
        Ok(enqueued_jobs)
    } else {
        Err(AICSchedulerError::ProcessExecutionFailed(format!(
            "aic exited with status {}",
            status
        )))
    }
}

fn insert_running_execution(
    db_id: &str,
    connection: Arc<Connection>,
) -> Result<i64, AICSchedulerError> {
    connection
        .execute(
            r#"
            INSERT INTO executions (db_id, status)
            VALUES (?1, 'running')
            "#,
            [db_id],
        )
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;
    Ok(connection.last_insert_rowid())
}

fn update_execution_status(
    execution_id: i64,
    status: &str,
    connection: Arc<Connection>,
) -> Result<(), AICSchedulerError> {
    connection
        .execute(
            r#"
            UPDATE executions
            SET status = ?2
            WHERE id = ?1
            "#,
            rusqlite::params![execution_id, status],
        )
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;
    Ok(())
}

async fn db_has_pending_batch_calls(
    db_id: &str,
    connection: Arc<Connection>,
    transport: Arc<dyn ActivityInfoTransport>,
) -> Result<bool, AICSchedulerError> {
    let mut stmt = connection
        .prepare(
            r#"
            SELECT id, handle
            FROM batch_calls
            WHERE db_id = ?1
            "#,
        )
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;

    let rows = stmt
        .query_map([db_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,    // id
                row.get::<_, String>(1)?, // handle
            ))
        })
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;

    let mut has_pending = false;
    let mut pending_count = 0usize;

    for row in rows {
        let (id, handle) = row.map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;
        let batch_status = transport
            .get_job_status(handle.as_str())
            .await
            .map_err(|err| AICSchedulerError::ActivityInfoQueryFailed(err.to_string()))?;
        match batch_status.state {
            Some(State::Completed | State::Failed) => {
                if batch_status.state == Some(State::Failed) {
                    warn!(
                        event = "scheduler.batch.job.failed",
                        job_id = %handle,
                        error = ?batch_status.error
                    );
                }
                connection
                    .execute(
                        r#"
                        DELETE FROM batch_calls
                        WHERE id = ?1
                        "#,
                        [id],
                    )
                    .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;
            }
            Some(State::Started) | None => {
                has_pending = true;
                pending_count += 1;
            }
        }
    }
    info!(
        event = "scheduler.batch.pending.checked",
        pending_count, has_pending
    );
    Ok(has_pending)
}

async fn db_has_recent_record_updates(
    db_id: &str,
    connection: Arc<Connection>,
    transport: Arc<dyn ActivityInfoTransport>,
    ignore_audit_user_email: &str,
) -> Result<bool, AICSchedulerError> {
    // Find the most recent completed execution timestamp for this DB
    let mut stmt = connection
        .prepare(
            r#"
            SELECT CAST(strftime('%s', created_at) AS INTEGER)
            FROM executions
            WHERE db_id = ?1
              AND status IN ('dispatched_with_jobs', 'dispatched_no_jobs')
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;

    let latest_completed_execution: Option<i64> = stmt
        .query_row([db_id], |row| row.get(0))
        .optional()
        .map_err(|err| AICSchedulerError::DBQueryFailed(err.to_string()))?;

    if latest_completed_execution.is_none() {
        info!(
            event = "scheduler.audit.no_previous_execution",
            "no previous executions found for this database; treating as having recent updates"
        );
        return Ok(true);
    }

    // Set upper bound to current time
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let end_time_ms = latest_completed_execution
        .map(|ts_secs| ts_secs.saturating_mul(1_000))
        .expect("latest_completed_execution is known to be Some at this point");

    let audit_logs = transport
        .audit_database(
            db_id,
            AuditDatabaseRequest {
                start_time: now_ms,
                end_time: Some(end_time_ms),
                resource_filter: None,
                type_filter: Some(vec![TypeFilter::Record]),
            },
        )
        .await
        .map_err(|err| AICSchedulerError::ActivityInfoQueryFailed(err.to_string()))?;
    Ok(match audit_logs.events {
        Some(events) => {
            let total_events = events.len();
            let effective_events = events
                .iter()
                .filter(|event| {
                    event
                        .user
                        .as_ref()
                        .is_none_or(|user| user.email.as_str() != ignore_audit_user_email)
                })
                .count();
            info!(
                event = "scheduler.audit.events.evaluated",
                audit_events_total = total_events,
                audit_events_effective = effective_events
            );
            events.iter().any(|event| {
                event
                    .user
                    .as_ref()
                    .is_none_or(|user| user.email.as_str() != ignore_audit_user_email)
            })
        }
        None => false,
    })
}

async fn run_migrations(db: Arc<Connection>) -> Result<(), AICSchedulerError> {
    db.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS batch_calls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            db_id TEXT NOT NULL,
            handle TEXT NOT NULL,
            created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS executions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            db_id TEXT NOT NULL,
            status TEXT NOT NULL CHECK (
                status IN (
                    'running',
                    'dispatched_with_jobs',
                    'dispatched_no_jobs',
                    'failed'
                )
            ),
            created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_batch_calls_db_id
            ON batch_calls(db_id);

        CREATE UNIQUE INDEX IF NOT EXISTS idx_batch_calls_handle_unique
            ON batch_calls(handle);

        CREATE INDEX IF NOT EXISTS idx_executions_db_id
            ON executions(db_id);
        "#,
    )
    .map_err(|err| AICSchedulerError::DBMigrationFailed(err.to_string()))?;

    Ok(())
}
