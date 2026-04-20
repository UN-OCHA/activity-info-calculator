use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Success,
    Failed,
    Pending,
    Unknown,
}

impl RunStatus {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Success => "✓",
            Self::Failed => "✗",
            Self::Pending => "·",
            Self::Unknown => " ",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TimeWindow {
    pub slot_start: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct DatabaseRow {
    pub database_id: String,
    pub database_name: String,
    pub is_registered: bool,
    pub is_selected: bool,
    pub slots: Vec<RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerConfig {
    pub database_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub slot_epoch_ms: i64,
    pub per_database: HashMap<String, RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerSnapshot {
    pub config: SchedulerConfig,
    pub runs: Vec<RunRecord>,
}

#[derive(Debug, Clone)]
pub struct SchedulerState {
    pub rows: Vec<DatabaseRow>,
    pub windows: Vec<TimeWindow>,
    pub selected_row: usize,
    pub selected_col: usize,
    pub cadence: String,
    pub last_refresh: Option<DateTime<Utc>>,
    pub message: String,
}

impl Default for SchedulerState {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            windows: Vec::new(),
            selected_row: 0,
            selected_col: 0,
            cadence: "*/5 * * * *".to_string(),
            last_refresh: None,
            message: String::new(),
        }
    }
}

fn floor_to_interval(ts: DateTime<Utc>, interval_minutes: i64) -> DateTime<Utc> {
    let interval_ms = interval_minutes.max(1) * 60 * 1000;
    let ts_ms = ts.timestamp_millis();
    let floored_ms = ts_ms - ts_ms.rem_euclid(interval_ms);
    DateTime::<Utc>::from_timestamp_millis(floored_ms).unwrap_or(ts)
}

pub fn build_time_windows(
    now: DateTime<Utc>,
    count: usize,
    interval_minutes: i64,
    future_lookahead_slots: usize,
) -> Vec<TimeWindow> {
    let safe_interval = interval_minutes.max(1);
    let end =
        floor_to_interval(now, safe_interval) + Duration::minutes((future_lookahead_slots as i64) * safe_interval);
    (0..count)
        .rev()
        .map(|offset| TimeWindow {
            slot_start: end - Duration::minutes((offset as i64) * safe_interval),
        })
        .collect()
}

pub fn project_rows(
    all_databases: &[(String, String)],
    snapshot: &SchedulerSnapshot,
    windows: &[TimeWindow],
) -> Vec<DatabaseRow> {
    let registered: HashSet<&str> = snapshot.config.database_ids.iter().map(String::as_str).collect();
    let mut runs_by_slot = BTreeMap::<i64, &RunRecord>::new();
    for run in &snapshot.runs {
        runs_by_slot.insert(run.slot_epoch_ms, run);
    }

    all_databases
        .iter()
        .map(|(id, label)| {
            let mut slots = Vec::with_capacity(windows.len());
            for window in windows {
                let key = window.slot_start.timestamp_millis();
                let status = runs_by_slot
                    .get(&key)
                    .and_then(|run| run.per_database.get(id))
                    .copied()
                    .unwrap_or(RunStatus::Unknown);
                slots.push(status);
            }

            DatabaseRow {
                database_id: id.clone(),
                database_name: label.clone(),
                is_registered: registered.contains(id.as_str()),
                is_selected: registered.contains(id.as_str()),
                slots,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_aligned_to_five_minutes() {
        let now = DateTime::parse_from_rfc3339("2026-04-20T12:07:31Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let windows = build_time_windows(now, 3, 5, 0);
        assert_eq!(windows[0].slot_start.to_rfc3339(), "2026-04-20T11:55:00+00:00");
        assert_eq!(windows[2].slot_start.to_rfc3339(), "2026-04-20T12:05:00+00:00");
    }

    #[test]
    fn projection_uses_unknown_when_slot_missing() {
        let snapshot = SchedulerSnapshot {
            config: SchedulerConfig {
                database_ids: vec!["db1".to_string()],
            },
            runs: vec![],
        };
        let now = DateTime::parse_from_rfc3339("2026-04-20T12:07:31Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let windows = build_time_windows(now, 1, 5, 0);
        let rows = project_rows(
            &[("db1".to_string(), "Database 1".to_string())],
            &snapshot,
            &windows,
        );
        assert_eq!(rows[0].slots[0], RunStatus::Unknown);
        assert!(rows[0].is_registered);
    }

    #[test]
    fn windows_follow_custom_interval() {
        let now = DateTime::parse_from_rfc3339("2026-04-20T12:17:31Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let windows = build_time_windows(now, 3, 15, 0);
        assert_eq!(windows[0].slot_start.to_rfc3339(), "2026-04-20T11:45:00+00:00");
        assert_eq!(windows[2].slot_start.to_rfc3339(), "2026-04-20T12:15:00+00:00");
    }

    #[test]
    fn windows_include_future_lookahead() {
        let now = DateTime::parse_from_rfc3339("2026-04-20T12:07:31Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let windows = build_time_windows(now, 4, 5, 3);
        assert_eq!(windows[0].slot_start.to_rfc3339(), "2026-04-20T12:00:00+00:00");
        assert_eq!(windows[3].slot_start.to_rfc3339(), "2026-04-20T12:15:00+00:00");
    }
}
