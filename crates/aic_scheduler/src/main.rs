//! `aic_scheduler` decides when to run the `aic` calculator for a set of ActivityInfo databases.
//!
//! ## High-level behavior
//! For each configured database id, the scheduler:
//! - Checks whether there are pending batch jobs (previous `aic` runs that enqueued long-running
//!   jobs). If any are still running, the DB is skipped.
//! - Otherwise checks the ActivityInfo database audit log to decide whether the DB has changed
//!   since the most recent completed dispatch. If not, the DB is skipped.
//! - If it should run, it spawns `aic` as a child process and ingests job ids from `aic`'s stdout
//!   (JSON lines), persisting them in SQLite.
//! - It records a single execution row per run and updates its status to a terminal value.
//!
//! ## Persistence model (SQLite)
//! - `batch_calls`: job handles (job ids) that must complete before the next dispatch.
//! - `executions`: one row per dispatch attempt, with a status constrained by a `CHECK` constraint.
//!
//! The scheduler is intentionally conservative: it prefers skipping to avoid duplicate dispatches
//! while jobs are still running.

use crate::config::load_config;
use crate::configure::{configure_systemd, ConfigureArgs};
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
use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as TokioCommand;
use tracing::{error, info, info_span, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

mod config;
mod configure;
mod error;

/// Default email address to ignore in audit evaluation.
///
/// This is typically the "calculator user" that writes back computed fields; those writes should
/// not trigger re-scheduling.
const DEFAULT_IGNORE_AUDIT_USER_EMAIL: &str = "dbowner@hpc.tools";
const DEFAULT_MAX_REPEAT: usize = 1;

/// CLI arguments for `aic_scheduler`.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Optional subcommand; when omitted, scheduler runs once.
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    run: RunArgs,
}

#[derive(clap::Subcommand, Debug)]
enum Command {
    /// Configure or update a systemd user timer for this scheduler.
    Configure(ConfigureArgs),
}

/// Runtime arguments for a single scheduler execution.
#[derive(clap::Args, Debug, Clone)]
pub(crate) struct RunArgs {
    /// Path of the YAML configuration file.
    #[arg(short, long, default_value = "./config.yaml")]
    pub(crate) config_path: String,

    /// Path to the scheduler SQLite database file.
    #[arg(short, long, default_value = "./aic.db")]
    pub(crate) db_path: String,

    /// Path to the `aic` executable to spawn.
    #[arg(long, default_value = "aic")]
    pub(crate) aic_bin: String,

    /// Log output format for the scheduler itself.
    #[arg(long, value_enum, default_value_t = LogFormat::Json)]
    pub(crate) log_format: LogFormat,
}

/// Arguments for generating and enabling systemd units.
/// Log encoding used by both the scheduler and the spawned `aic` process.
#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum LogFormat {
    Json,
    Pretty,
}

impl LogFormat {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            LogFormat::Json => "json",
            LogFormat::Pretty => "pretty",
        }
    }
}

/// One JSON line written by `aic` to stdout when it enqueues a batch job.
///
/// The scheduler treats stdout as an IPC channel for job handles. Stderr is reserved for logs.
#[derive(Debug, serde::Deserialize)]
struct EnqueuedJobOutput {
    db_id: String,
    job_id: String,
}

/// Creates a unique identifier for this scheduler run (used for log correlation).
fn build_run_id() -> String {
    let epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("aic-scheduler-{}-{}", std::process::id(), epoch_ms)
}

/// Scheduler entrypoint.
///
/// Initializes tracing, loads config, opens SQLite, builds an ActivityInfo transport, then
/// evaluates and potentially dispatches `aic` for each configured database id.
#[tokio::main]
async fn main() -> Result<(), Box<AICSchedulerError>> {
    // Load variables from .env into std::env
    dotenv().ok();

    // Set up logging, filtering logs with level INFO or above by default
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // Parse arguments from the command line input
    let cli = Cli::parse();
    if let Some(Command::Configure(args)) = cli.command {
        return configure_systemd(args).map_err(Box::new);
    }
    let args = cli.run;
    let fmt_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    match args.log_format {
        LogFormat::Json => tracing_subscriber::registry()
            .with(
                fmt_layer
                    .json()
                    .with_current_span(true)
                    .with_thread_names(true)
                    .flatten_event(true),
            )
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
        log_format = args.log_format.as_str()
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
    let connection = Arc::new(
        Connection::open(Path::new(&args.db_path))
            .map_err(|err| AICSchedulerError::DBPathInvalid(err))?,
    );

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

    let global_max_repeat = configuration.max_repeat.unwrap_or(DEFAULT_MAX_REPEAT);
    for db in configuration.scheduled_databases() {
        let db_span = info_span!("database", db_id = %db.id);
        let _db_guard = db_span.enter();
        let effective_max_repeat = db.max_repeat.unwrap_or(global_max_repeat);
        let result = maybe_schedule(
            db.id.as_str(),
            connection.clone(),
            transport.clone(),
            args.aic_bin.as_str(),
            args.log_format,
            ignore_audit_user_email,
            effective_max_repeat,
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

/// Result of evaluating and (optionally) scheduling a database.
#[derive(Debug)]
enum AICSchedulingResult {
    SchedulingSkipped(String),
    SchedulingSucceeded,
    SchedulingFailed(AICSchedulerError),
}

#[derive(Debug, Clone, Copy)]
struct AuditEventStats {
    total: usize,
    effective: usize,
}

/// Decides whether to dispatch `aic` for a single ActivityInfo database id.
///
/// This function is intentionally conservative:
/// - If there are pending batch jobs, it skips.
/// - If there are no recent non-calculator audit events, it skips.
/// - Otherwise it inserts an `executions` row, spawns `aic`, ingests any job ids, and updates the
///   execution status.
async fn maybe_schedule(
    db_id: &str,
    connection: Arc<Connection>,
    transport: Arc<dyn ActivityInfoTransport>,
    aic_bin: &str,
    log_format: LogFormat,
    ignore_audit_user_email: &str,
    max_repeat: usize,
) -> AICSchedulingResult {
    info!(
        event = "scheduler.db.evaluate.start",
        ignore_audit_user_email = %ignore_audit_user_email,
        max_repeat
    );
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
    let audit_stats = match db_audit_event_stats(
        db_id,
        connection.clone(),
        transport,
        ignore_audit_user_email,
    )
    .await
    {
        Ok(stats) => stats,
        Err(err) => return AICSchedulingResult::SchedulingFailed(err),
    };

    let should_run = if audit_stats.effective > 0 {
        if let Err(err) = set_repeat_calc_counter(db_id, 1, connection.clone()) {
            return AICSchedulingResult::SchedulingFailed(err);
        }
        info!(
            event = "scheduler.repeat_calc.reset",
            repeat_calc = 1,
            reason = "effective_user_changes"
        );
        true
    } else if audit_stats.total > 0 {
        let current_repeat = match get_repeat_calc_counter(db_id, connection.clone()) {
            Ok(value) => value,
            Err(err) => return AICSchedulingResult::SchedulingFailed(err),
        };
        if current_repeat < max_repeat {
            let next_repeat = current_repeat + 1;
            if let Err(err) = set_repeat_calc_counter(db_id, next_repeat, connection.clone()) {
                return AICSchedulingResult::SchedulingFailed(err);
            }
            info!(
                event = "scheduler.repeat_calc.increment",
                repeat_calc = next_repeat,
                max_repeat,
                reason = "dbowner_only_changes"
            );
            true
        } else {
            return AICSchedulingResult::SchedulingSkipped(format!(
                "DB has only dbowner changes and repeat_calc={} reached max_repeat={}",
                current_repeat, max_repeat
            ));
        }
    } else {
        return AICSchedulingResult::SchedulingSkipped("DB has no recent audit events".to_string());
    };

    if !should_run {
        return AICSchedulingResult::SchedulingSkipped("DB not selected for run".to_string());
    }

    let execution_id = match insert_running_execution(db_id, connection.clone()) {
        Ok(id) => id,
        Err(err) => return AICSchedulingResult::SchedulingFailed(err),
    };
    info!(event = "scheduler.db.dispatch.start", execution_id);
    let dispatch_result =
        dispatch_aic_and_record_handles(db_id, connection.clone(), aic_bin, log_format).await;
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

/// Spawns `aic` for `db_id`, ingests any enqueued job ids from stdout, and persists them.
///
/// `aic` is expected to:
/// - write logs to stderr
/// - write JSON-lines to stdout with `{ db_id, job_id }` for each enqueued job
///
/// Returns the number of ingested job ids.
async fn dispatch_aic_and_record_handles(
    db_id: &str,
    connection: Arc<Connection>,
    aic_bin: &str,
    log_format: LogFormat,
) -> Result<usize, AICSchedulerError> {
    let mut child = TokioCommand::new(aic_bin)
        .arg(db_id)
        .arg("--log-format")
        .arg(log_format.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err))?;

    let stdout = child.stdout.take().ok_or_else(|| {
        AICSchedulerError::ProcessExecutionFailed(std::io::Error::new(
            ErrorKind::BrokenPipe,
            "failed to capture aic stdout",
        ))
    })?;
    let mut lines = BufReader::new(stdout).lines();
    let mut enqueued_jobs = 0usize;

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err))?
    {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: EnqueuedJobOutput = serde_json::from_str(trimmed)
            .map_err(|err| AICSchedulerError::ProcessExecutionFailed(std::io::Error::from(err)))?;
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
            .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;
        info!(event = "scheduler.dispatch.job_id.ingested", job_id = %ingested_job_id);
        enqueued_jobs += 1;
    }

    let status = child
        .wait()
        .await
        .map_err(|err| AICSchedulerError::ProcessExecutionFailed(err))?;
    if status.success() {
        info!(
            event = "scheduler.dispatch.process.exited",
            exit_code = status.code(),
            enqueued_jobs_count = enqueued_jobs
        );
        Ok(enqueued_jobs)
    } else {
        Err(AICSchedulerError::ProcessExecutionFailed(
            std::io::Error::new(
                ErrorKind::Other,
                format!("aic exited with status {}", status),
            ),
        ))
    }
}

/// Inserts a new execution row with status `running`.
///
/// The returned `execution_id` is later updated in-place to a terminal status.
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
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;
    Ok(connection.last_insert_rowid())
}

/// Updates an execution row to its final status.
///
/// Allowed statuses are enforced by the SQLite schema (`CHECK` constraint).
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
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;
    Ok(())
}

/// Returns the current repeat propagation counter for `db_id`.
///
/// Missing rows are treated as `0`.
fn get_repeat_calc_counter(
    db_id: &str,
    connection: Arc<Connection>,
) -> Result<usize, AICSchedulerError> {
    let value: Option<i64> = connection
        .query_row(
            r#"
            SELECT repeat_calc
            FROM repeat_calc_state
            WHERE db_id = ?1
            "#,
            [db_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(AICSchedulerError::DBQueryFailed)?;
    Ok(value.unwrap_or(0).max(0) as usize)
}

/// Sets the repeat propagation counter for `db_id`.
fn set_repeat_calc_counter(
    db_id: &str,
    repeat_calc: usize,
    connection: Arc<Connection>,
) -> Result<(), AICSchedulerError> {
    connection
        .execute(
            r#"
            INSERT INTO repeat_calc_state (db_id, repeat_calc)
            VALUES (?1, ?2)
            ON CONFLICT(db_id) DO UPDATE
            SET repeat_calc = excluded.repeat_calc,
                updated_at = CURRENT_TIMESTAMP
            "#,
            rusqlite::params![db_id, repeat_calc as i64],
        )
        .map_err(AICSchedulerError::DBQueryFailed)?;
    Ok(())
}

/// Returns `true` when this DB has job handles that are not yet terminal.
///
/// The scheduler checks all rows in `batch_calls` for this DB and queries ActivityInfo `/jobs/{id}`.
/// When a job reaches a terminal state, its handle row is deleted.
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
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;

    let rows = stmt
        .query_map([db_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,    // id
                row.get::<_, String>(1)?, // handle
            ))
        })
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;

    let mut has_pending = false;
    let mut pending_count = 0usize;

    for row in rows {
        let (id, handle) = row.map_err(|err| AICSchedulerError::DBQueryFailed(err))?;
        let batch_status = transport
            .get_job_status(handle.as_str())
            .await
            .map_err(|err| AICSchedulerError::ActivityInfoQueryFailed(Box::from(err)))?;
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
                    .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;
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

/// Returns audit event counts for this DB since the latest completed execution.
///
/// The scheduler queries ActivityInfo database audit logs and ignores events authored by the
/// configured calculator user email (to avoid self-triggering loops).
///
/// If the DB has never been dispatched before (no execution row), this function evaluates from
/// "now", which typically yields zero events.
async fn db_audit_event_stats(
    db_id: &str,
    connection: Arc<Connection>,
    transport: Arc<dyn ActivityInfoTransport>,
    ignore_audit_user_email: &str,
) -> Result<AuditEventStats, AICSchedulerError> {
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
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;

    let latest_completed_execution: Option<i64> = stmt
        .query_row([db_id], |row| row.get(0))
        .optional()
        .map_err(|err| AICSchedulerError::DBQueryFailed(err))?;

    // Set upper bound to current time
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let end_time_ms = latest_completed_execution
        .map(|ts_secs| ts_secs.saturating_mul(1_000))
        .unwrap_or(now_ms);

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
        .map_err(|err| AICSchedulerError::ActivityInfoQueryFailed(Box::from(err)))?;
    let (total_events, effective_events) = match audit_logs.events {
        Some(events) => {
            let total = events.len();
            let effective = events
                .iter()
                .filter(|event| {
                    event
                        .user
                        .as_ref()
                        .is_none_or(|user| user.email.as_str() != ignore_audit_user_email)
                })
                .count();
            (total, effective)
        }
        None => (0, 0),
    };
    info!(
        event = "scheduler.audit.events.evaluated",
        audit_events_total = total_events,
        audit_events_effective = effective_events
    );
    Ok(AuditEventStats {
        total: total_events,
        effective: effective_events,
    })
}

/// Creates the SQLite tables and indexes used by the scheduler.
///
/// This migration is intentionally "fresh-table only": it uses `CREATE TABLE IF NOT EXISTS` and
/// does not attempt to backfill or transform existing data beyond ensuring the schema exists.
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

        CREATE TABLE IF NOT EXISTS repeat_calc_state (
            db_id TEXT PRIMARY KEY,
            repeat_calc INTEGER NOT NULL DEFAULT 0,
            updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_batch_calls_db_id
            ON batch_calls(db_id);

        CREATE UNIQUE INDEX IF NOT EXISTS idx_batch_calls_handle_unique
            ON batch_calls(handle);

        CREATE INDEX IF NOT EXISTS idx_executions_db_id
            ON executions(db_id);

        CREATE INDEX IF NOT EXISTS idx_repeat_calc_state_updated_at
            ON repeat_calc_state(updated_at);
        "#,
    )
    .map_err(|err| AICSchedulerError::DBMigrationFailed(err))?;

    Ok(())
}
