# AIC Scheduler Specification

## Purpose

`aic_scheduler` is the orchestration component for asynchronous external-calculation runs.

Its responsibilities are:

1. Decide whether a database should be processed now.
2. Prevent overlapping runs while previous batch jobs are still in progress.
3. Trigger `aic` in non-blocking batch mode.
4. Capture emitted ActivityInfo job IDs from `aic` and persist them.
5. Poll persisted job IDs on subsequent scheduler cycles to detect completion/failure.

It does **not** execute formulas directly. Formula evaluation and ActivityInfo update dispatch are done by the `aic` binary.

---

## High-Level Architecture

- **Scheduler process**: `crates/aic_scheduler/src/main.rs`
- **Runner process**: `crates/aic/src/main.rs` (`aic` CLI)
- **Shared ActivityInfo transport**: `aic_core::ReqwestTransport`
- **Persistence**: local SQLite database (`aic.db` by default)

The scheduler runs through configured DB IDs, checks preconditions, and dispatches `aic` only when safe and necessary.

---

## Inputs and Configuration

## CLI arguments

- `--config-path` / `-c` (default `./config.yaml`): YAML file listing DB IDs
- `--db-path` / `-d` (default `./aic.db`): SQLite file path
- `--aic-bin` (default `aic`): executable path/name for the `aic` subprocess

## Environment variables

- `API_TOKEN` (**required**): bearer token for ActivityInfo API
- `AIC_BASE_URL` (optional): base URL; when set, scheduler uses `${AIC_BASE_URL}/resources`

## Config file schema

`config.yaml`:

```yaml
database_ids:
  - "db_1"
  - "db_2"
```

---

## Database Schema

Scheduler manages three tables:

## `batch_calls`

Tracks asynchronous ActivityInfo jobs that were enqueued by `aic`.

- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `db_id TEXT NOT NULL`
- `handle TEXT NOT NULL` (ActivityInfo job ID)
- `created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP`

Indexes:

- `idx_batch_calls_db_id` on `db_id`
- `idx_batch_calls_handle_unique` unique index on `handle` (dedupe protection)

## `executions`

Tracks scheduler dispatch lifecycle for each database run attempt.

- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `db_id TEXT NOT NULL`
- `status TEXT NOT NULL` (`running`, `dispatched_with_jobs`, `dispatched_no_jobs`, `failed`)
- `created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP`

Indexes:

- `idx_executions_db_id` on `db_id`

## `repeat_calc_state`

Tracks calculator-only propagation progress per database.

- `db_id TEXT PRIMARY KEY`
- `repeat_calc INTEGER NOT NULL DEFAULT 0`
- `updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP`

Indexes:

- `idx_repeat_calc_state_updated_at` on `updated_at`

---

## Core Scheduling Logic

For each configured DB ID, scheduler applies this sequence:

1. **Pending batch gate**: if DB has unfinished batch jobs, skip scheduling.
2. **Audit evaluation**: compute `audit_events_total` and `audit_events_effective` (excluding configured calculator email).
3. **Repeat decision**: use `repeat_calc` counter + `max_repeat` to decide whether to run on calculator-only changes.
4. **Dispatch**: spawn `aic` with non-wait mode.
5. **Ingest handles**: parse stdout JSON lines from `aic` and upsert into `batch_calls`.
6. **Execution status**: write lifecycle rows to `executions`.

---

## Detailed Behavior

## 1) Pending batch gate

Function: `db_has_pending_batch_calls(...)`

- Reads `batch_calls` rows for the DB.
- For each `handle`, queries ActivityInfo via `get_job_status(handle)`.
- If state is:
  - `Completed` or `Failed`:
    - delete row from `batch_calls`
    - if `Failed`, log warning with API error
  - `Started` or missing/unknown state:
    - mark DB as having pending work

If any handle remains pending, scheduler returns `SchedulingSkipped("DB still has pending batch job calls")`.

## 2) Audit evaluation and repeat gate

Functions: `db_audit_event_stats(...)`, `get_repeat_calc_counter(...)`, `set_repeat_calc_counter(...)`

- Scheduler loads latest completed dispatch timestamp for DB from `executions` with
  `status IN ('dispatched_with_jobs', 'dispatched_no_jobs')`.
- Calls `audit_database(db_id, request)` with `type_filter = [RECORD]`.
- Computes:
  - `audit_events_total`: all returned record audit events
  - `audit_events_effective`: same events excluding `user.email == ignore_audit_user_email`

Decision rules:

1. If `audit_events_effective > 0`:
   - user changes exist
   - set `repeat_calc` to `1`
   - run `aic`
2. Else if `audit_events_total > 0` and `audit_events_effective == 0`:
   - only calculator (`dbowner`) changes exist
   - if `repeat_calc < max_repeat`:
     - increment `repeat_calc`
     - run `aic`
   - else: skip DB
3. Else if `audit_events_total == 0`:
   - skip DB

`max_repeat` can be provided globally in config and overridden per DB.

## 3) Dispatching `aic`

Function: `dispatch_aic_and_record_handles(...)`

Subprocess invocation:

```text
<aic-bin> <db_id> --log-format <json|pretty>
```

Process IO policy:

- `stdout`: captured and parsed by scheduler
- `stderr`: inherited (human logs pass through directly)

Before dispatch, scheduler inserts an `executions` row with `status='running'`.

After process completion:

- updates the same `executions` row from `running` to:
  - `dispatched_with_jobs` on success with enqueued job ids
  - `dispatched_no_jobs` on success without enqueued job ids
  - `failed` on subprocess failure

> Note: the `completed` execution status means **dispatch completed**, not that all ActivityInfo batch jobs have finished. Batch completion is governed by `batch_calls` polling in later cycles.

## 4) Job-handle ingestion format

Scheduler expects each relevant `stdout` line from `aic` to be valid JSON:

```json
{"db_id":"<database-id>","job_id":"<job-id>"}
```

Rules:

- Empty lines are ignored.
- Non-JSON lines are treated as process execution failure.
- Lines with mismatched `db_id` are ignored and warned.
- Handles are persisted with:
  - `INSERT OR IGNORE INTO batch_calls (db_id, handle)`

---

## Error Handling and Failure Modes

Scheduler surfaces structured error variants (`AICSchedulerError`) for:

- config loading/parsing failures
- DB open/migration/query failures
- ActivityInfo API failures
- subprocess spawn/parse/exit failures (`ProcessExecutionFailed`)

Behavior per DB on failure:

- Scheduler logs the failure for that DB.
- Scheduler continues with other configured DB IDs.

---

## Idempotency and Concurrency Model

- Deduplication by unique `handle` prevents duplicate job tracking when output is replayed.
- Pending-gate check ensures a DB is not re-dispatched while earlier batch jobs are still running.
- Scheduler currently processes DBs sequentially in one process.

---

## Operational Notes

- Run interval/cadence is external (cron, systemd timer, workflow runner, etc.).
- Scheduler is safe to rerun frequently; DB/API gates prevent unnecessary work.
- `aic` can be swapped via `--aic-bin` for testing or wrapper scripts.

---

## Non-Goals

- Scheduler does not execute formulas itself.
- Scheduler does not mutate ActivityInfo records directly.
- Scheduler does not guarantee strict exactly-once semantics across host crashes without additional transactional process supervision.

---

## Future Enhancements (Optional)

- Persist richer `batch_calls` metadata (`status`, `last_checked_at`, `error_json`).
- Add subprocess timeout/kill policy.
- Add structured scheduler output mode (metrics/JSON).
- Add max retries and backoff by DB.
- Add separate `executions` status for "dispatched_with_jobs" vs "dispatched_no_jobs".
