use crate::services::activityinfo::ActivityInfoService;
use crate::services::cloudflare::CloudflareService;
use crate::state::{build_time_windows, project_rows, RunRecord, RunStatus, SchedulerConfig, SchedulerSnapshot, SchedulerState};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use std::collections::HashSet;

const WINDOW_COUNT: usize = 24;
const FUTURE_LOOKAHEAD_SLOTS: usize = 3;
const GLOBAL_EXECUTION_ROW_ID: &str = "__cloudflare_worker_executions__";
const GLOBAL_EXECUTION_ROW_NAME: &str = "Cloudflare Worker executions";

pub struct App {
    pub state: SchedulerState,
    activityinfo: ActivityInfoService,
    cloudflare: CloudflareService,
    all_databases: Vec<(String, String)>,
    last_poll: Option<DateTime<Utc>>,
    last_snapshot: Option<SchedulerSnapshot>,
    pub picker_open: bool,
    pub picker_index: usize,
    pub picker_rows: Vec<(String, String, bool)>,
    pub cron_editor_open: bool,
    pub cron_input: String,
    pub cron_cursor: usize,
    pub cron_error: Option<String>,
    pub logs_open: bool,
    pub logs_title: String,
    pub logs_lines: Vec<String>,
    pub logs_scroll: usize,
}

impl App {
    pub async fn new() -> Result<Self> {
        Ok(Self {
            state: SchedulerState::default(),
            activityinfo: ActivityInfoService::from_env()?,
            cloudflare: CloudflareService::from_env()?,
            all_databases: Vec::new(),
            last_poll: None,
            last_snapshot: None,
            picker_open: false,
            picker_index: 0,
            picker_rows: Vec::new(),
            cron_editor_open: false,
            cron_input: String::new(),
            cron_cursor: 0,
            cron_error: None,
            logs_open: false,
            logs_title: String::new(),
            logs_lines: Vec::new(),
            logs_scroll: 0,
        })
    }

    pub async fn refresh_data(&mut self) -> Result<()> {
        self.all_databases = self.activityinfo.list_databases().await?;
        let snapshot = self.cloudflare.fetch_snapshot(WINDOW_COUNT).await?;
        if let Some(cadence) = self.cloudflare.fetch_cloudflare_cadence().await? {
            self.state.cadence = cadence;
        }
        let now = Utc::now();
        let interval_minutes = self.cadence_interval_minutes();
        self.state.windows = build_time_windows(now, WINDOW_COUNT, interval_minutes, FUTURE_LOOKAHEAD_SLOTS);
        let cloudflare_runs_result = self
            .cloudflare
            .fetch_recent_execution_markers(interval_minutes, WINDOW_COUNT)
            .await;
        let snapshot_markers = Self::derive_markers_from_snapshot(&snapshot);
        let cloudflare_runs = match &cloudflare_runs_result {
            Ok(runs) => runs.markers.clone(),
            Err(_) => snapshot_markers.clone(),
        };
        let merged = self.merge_cloudflare_runs(snapshot, &cloudflare_runs);
        let latest_slot_ts = merged
            .runs
            .iter()
            .filter_map(|run| DateTime::<Utc>::from_timestamp_millis(run.slot_epoch_ms))
            .max();
        let display_anchor = Self::choose_display_anchor(
            now,
            latest_slot_ts,
            interval_minutes,
            WINDOW_COUNT,
        );
        self.last_snapshot = Some(merged.clone());
        self.state.windows = build_time_windows(
            display_anchor,
            WINDOW_COUNT,
            interval_minutes,
            FUTURE_LOOKAHEAD_SLOTS,
        );
        self.rebuild_visible_rows(merged.config.database_ids.as_slice());
        self.state.last_refresh = Some(now);
        self.state.message = match cloudflare_runs_result {
            Ok(details) => {
                let sample_scripts = if details.sample_script_names.is_empty() {
                    "-".to_string()
                } else {
                    details.sample_script_names.join(",")
                };
                let raw_errors = if details.graphql_errors.is_empty() {
                    "-".to_string()
                } else {
                    details
                        .graphql_errors
                        .iter()
                        .take(2)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | ")
                };
                let compact_errors = Self::compact_footer_field(raw_errors.as_str(), 120);
                let msg = format!(
                    "CF exec={} src={} snap={} acc={} f={} m={} t={} scripts={} err={}",
                    cloudflare_runs.len(),
                    details.source.as_str(),
                    snapshot_markers.len(),
                    details.accounts_count,
                    details.fetched_rows,
                    details.script_matched_rows,
                    details.timestamp_rows,
                    Self::compact_footer_field(sample_scripts.as_str(), 40),
                    compact_errors,
                );
                Self::compact_footer_field(msg.as_str(), 110)
            }
            Err(err) => {
                let marker_count = cloudflare_runs.len();
                let snapshot_count = snapshot_markers.len();
                let msg = format!(
                    "CF exec={} src=snapshot snap={} acc=0 f=0 m=0 t={} scripts=- err={}",
                    marker_count, snapshot_count, marker_count, err
                );
                Self::compact_footer_field(msg.as_str(), 110)
            }
        };
        self.last_poll = Some(now);
        Ok(())
    }

    pub fn should_auto_refresh(&self) -> bool {
        self.last_poll
            .map(|ts| Utc::now() - ts > Duration::seconds(30))
            .unwrap_or(false)
    }

    pub fn next_row(&mut self) {
        if self.logs_open {
            self.logs_scroll_down();
            return;
        }
        if self.picker_open {
            self.next_picker_row();
            return;
        }
        if self.state.rows.is_empty() {
            return;
        }
        self.state.selected_row = (self.state.selected_row + 1) % self.state.rows.len();
    }

    pub fn previous_row(&mut self) {
        if self.logs_open {
            self.logs_scroll_up();
            return;
        }
        if self.picker_open {
            self.previous_picker_row();
            return;
        }
        if self.state.rows.is_empty() {
            return;
        }
        if self.state.selected_row == 0 {
            self.state.selected_row = self.state.rows.len() - 1;
        } else {
            self.state.selected_row -= 1;
        }
    }

    pub fn next_column(&mut self) {
        if self.logs_open {
            return;
        }
        if self.state.windows.is_empty() {
            return;
        }
        self.state.selected_col = (self.state.selected_col + 1) % self.state.windows.len();
    }

    pub fn previous_column(&mut self) {
        if self.logs_open {
            return;
        }
        if self.state.windows.is_empty() {
            return;
        }
        if self.state.selected_col == 0 {
            self.state.selected_col = self.state.windows.len() - 1;
        } else {
            self.state.selected_col -= 1;
        }
    }

    pub fn toggle_selected_database(&mut self) {
        if self.logs_open {
            return;
        }
        if self.picker_open {
            self.toggle_picker_row();
            return;
        }
        if let Some(row) = self.state.rows.get_mut(self.state.selected_row) {
            row.is_selected = !row.is_selected;
        }
    }

    pub fn select_all(&mut self) {
        if self.logs_open {
            return;
        }
        if self.picker_open {
            for row in &mut self.picker_rows {
                row.2 = true;
            }
            return;
        }
        for row in &mut self.state.rows {
            row.is_selected = true;
        }
    }

    pub fn select_none(&mut self) {
        if self.logs_open {
            return;
        }
        if self.picker_open {
            for row in &mut self.picker_rows {
                row.2 = false;
            }
            return;
        }
        for row in &mut self.state.rows {
            row.is_selected = false;
        }
    }

    pub async fn save_registration(&mut self) -> Result<()> {
        let mut selected = self
            .state
            .rows
            .iter()
            .filter(|row| row.database_id != GLOBAL_EXECUTION_ROW_ID)
            .filter(|row| row.is_selected)
            .map(|row| row.database_id.clone())
            .collect::<Vec<_>>();
        selected.sort();

        let config = SchedulerConfig {
            database_ids: selected,
        };

        let updated = self.cloudflare.save_config(&config).await?;
        self.cloudflare
            .update_cloudflare_trigger(self.state.cadence.as_str())
            .await?;
        self.state.windows = build_time_windows(
            Utc::now(),
            WINDOW_COUNT,
            self.cadence_interval_minutes(),
            FUTURE_LOOKAHEAD_SLOTS,
        );
        for row in &mut self.state.rows {
            row.is_registered = updated.database_ids.iter().any(|id| id == &row.database_id);
            row.is_selected = row.is_registered;
        }
        self.state.message = format!("Saved {} registered database(s)", updated.database_ids.len());
        Ok(())
    }

    pub fn open_cron_editor(&mut self) {
        self.cron_editor_open = true;
        self.cron_input = self.state.cadence.clone();
        self.cron_cursor = self.cron_input.chars().count();
        self.cron_error = None;
        self.state.message = "Cron editor open: type expression, enter apply, esc cancel".to_string();
    }

    pub fn close_cron_editor(&mut self) {
        self.cron_editor_open = false;
        self.cron_error = None;
        self.state.message = "Cron editor closed".to_string();
    }

    pub fn cron_push_char(&mut self, ch: char) {
        let byte_idx = self.char_to_byte_index(self.cron_cursor);
        self.cron_input.insert(byte_idx, ch);
        self.cron_cursor += 1;
        self.cron_error = None;
    }

    pub fn cron_backspace(&mut self) {
        if self.cron_cursor == 0 {
            return;
        }
        let remove_at = self.cron_cursor - 1;
        let start = self.char_to_byte_index(remove_at);
        let end = self.char_to_byte_index(self.cron_cursor);
        self.cron_input.replace_range(start..end, "");
        self.cron_cursor -= 1;
        self.cron_error = None;
    }

    pub fn cron_move_left(&mut self) {
        if self.cron_cursor > 0 {
            self.cron_cursor -= 1;
        }
    }

    pub fn cron_move_right(&mut self) {
        let len = self.cron_input.chars().count();
        if self.cron_cursor < len {
            self.cron_cursor += 1;
        }
    }

    pub fn apply_cron_editor(&mut self) {
        if self.is_valid_cron(self.cron_input.as_str()) {
            self.state.cadence = self.cron_input.trim().to_string();
            self.state.windows = build_time_windows(
                Utc::now(),
                WINDOW_COUNT,
                self.cadence_interval_minutes(),
                FUTURE_LOOKAHEAD_SLOTS,
            );
            if let Some(configured_ids) = self
                .last_snapshot
                .as_ref()
                .map(|snapshot| snapshot.config.database_ids.clone())
            {
                self.rebuild_visible_rows(configured_ids.as_slice());
            }
            self.cron_editor_open = false;
            self.cron_error = None;
            self.state.message = format!(
                "Cadence changed to {}",
                self.state.cadence
            );
        } else {
            self.cron_error = Some("Invalid cron expression (expected 5 fields)".to_string());
        }
    }

    pub fn open_picker(&mut self) {
        self.picker_open = true;
        let selected_ids: HashSet<&str> = self
            .state.rows.iter().map(|row| row.database_id.as_str()).collect();
        self.picker_rows = self
            .all_databases
            .iter()
            .filter(|(_, label)| label.starts_with("HPC.tools"))
            .map(|(id, label)| (id.clone(), label.clone(), selected_ids.contains(id.as_str())))
            .collect();
        self.picker_index = 0;
        if self.picker_rows.is_empty() {
            self.state.message = "No databases match prefix HPC.tools".to_string();
            return;
        }
        self.state.message = "Picker open: j/k move, space toggle, enter apply, esc close".to_string();
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
        self.picker_rows.clear();
        self.state.message = "Picker closed".to_string();
    }

    pub async fn open_logs_for_selected_cell(&mut self) {
        let Some(row) = self.state.rows.get(self.state.selected_row) else {
            self.state.message = "No row selected".to_string();
            return;
        };
        let Some(window) = self.state.windows.get(self.state.selected_col) else {
            self.state.message = "No time window selected".to_string();
            return;
        };
        self.logs_open = true;
        self.logs_scroll = 0;
        self.logs_title = format!(
            "Execution logs: {} @ {}",
            row.database_name,
            window.slot_start.to_rfc3339()
        );
        self.logs_lines = vec!["Loading logs...".to_string()];
        let interval_minutes = self.cadence_interval_minutes();
        let slot_start = window.slot_start;
        match self
            .cloudflare
            .fetch_execution_logs_for_slot(slot_start, interval_minutes)
            .await
        {
            Ok(result) => {
                self.logs_lines = result.lines;
                self.logs_title = format!(
                    "Execution logs [{}]: {} @ {}",
                    result.source,
                    row.database_name,
                    slot_start.to_rfc3339()
                );
                self.state.message = "Loaded execution logs (Esc to close)".to_string();
            }
            Err(err) => {
                self.logs_lines = vec![format!("Failed to load execution logs: {err}")];
                self.state.message =
                    "Execution logs unavailable for selected slot (Esc to close)".to_string();
            }
        }
    }

    pub fn close_logs(&mut self) {
        self.logs_open = false;
        self.logs_title.clear();
        self.logs_lines.clear();
        self.logs_scroll = 0;
        self.state.message = "Closed execution logs".to_string();
    }

    pub fn logs_scroll_up(&mut self) {
        self.logs_scroll = self.logs_scroll.saturating_sub(1);
    }

    pub fn logs_scroll_down(&mut self) {
        let max_scroll = self.logs_lines.len().saturating_sub(1);
        self.logs_scroll = (self.logs_scroll + 1).min(max_scroll);
    }

    pub fn apply_picker(&mut self) {
        let selected = self
            .picker_rows
            .iter()
            .filter(|entry| entry.2)
            .map(|entry| entry.0.clone())
            .collect::<Vec<_>>();
        self.rebuild_visible_rows(selected.as_slice());
        self.picker_open = false;
        self.picker_rows.clear();
        self.state.message = "Selection applied. Press s to save registration".to_string();
    }

    fn next_picker_row(&mut self) {
        if self.picker_rows.is_empty() {
            return;
        }
        if self.picker_index + 1 < self.picker_rows.len() {
            self.picker_index += 1;
        }
    }

    fn previous_picker_row(&mut self) {
        if self.picker_rows.is_empty() {
            return;
        }
        if self.picker_index > 0 {
            self.picker_index -= 1;
        }
    }

    fn toggle_picker_row(&mut self) {
        if let Some(row) = self.picker_rows.get_mut(self.picker_index) {
            row.2 = !row.2;
        }
    }

    fn rebuild_visible_rows(&mut self, configured_database_ids: &[String]) {
        let Some(snapshot) = self.last_snapshot.as_ref() else {
            self.state.rows.clear();
            return;
        };
        let mut lookup = std::collections::HashMap::new();
        for (id, label) in &self.all_databases {
            lookup.insert(id.clone(), label.clone());
        }

        let mut configured_pairs = vec![(
            GLOBAL_EXECUTION_ROW_ID.to_string(),
            GLOBAL_EXECUTION_ROW_NAME.to_string(),
        )];
        configured_pairs.extend(configured_database_ids
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    lookup.get(id).cloned().unwrap_or_else(|| id.clone()),
                )
            })
            .collect::<Vec<_>>());

        let mut effective_snapshot = snapshot.clone();
        effective_snapshot.config.database_ids = configured_database_ids.to_vec();
        if !effective_snapshot
            .config
            .database_ids
            .iter()
            .any(|id| id == GLOBAL_EXECUTION_ROW_ID)
        {
            effective_snapshot
                .config
                .database_ids
                .insert(0, GLOBAL_EXECUTION_ROW_ID.to_string());
        }
        self.state.rows = project_rows(&configured_pairs, &effective_snapshot, &self.state.windows);
        self.trim_empty_time_columns();
        self.state.selected_row = self
            .state
            .selected_row
            .min(self.state.rows.len().saturating_sub(1));
    }

    fn is_valid_cron(&self, expr: &str) -> bool {
        let fields = expr.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 5 {
            return false;
        }
        fields.iter().all(|field| !field.trim().is_empty())
    }

    fn char_to_byte_index(&self, char_index: usize) -> usize {
        self.cron_input
            .char_indices()
            .nth(char_index)
            .map(|(idx, _)| idx)
            .unwrap_or(self.cron_input.len())
    }

    fn cadence_interval_minutes(&self) -> i64 {
        let minute_field = self
            .state
            .cadence
            .split_whitespace()
            .next()
            .unwrap_or("*");
        if let Some(step) = minute_field.strip_prefix("*/") {
            if let Ok(parsed) = step.parse::<i64>() {
                return parsed.max(1);
            }
        }
        5
    }

    fn merge_cloudflare_runs(
        &self,
        mut snapshot: SchedulerSnapshot,
        markers: &[(DateTime<Utc>, RunStatus)],
    ) -> SchedulerSnapshot {
        let mut runs_by_slot = std::collections::HashMap::<i64, usize>::new();
        for (idx, run) in snapshot.runs.iter().enumerate() {
            runs_by_slot.insert(run.slot_epoch_ms, idx);
        }

        for (ts, status) in markers {
            let slot_epoch_ms = self.floor_timestamp_to_slot(ts).timestamp_millis();
            let run_idx = if let Some(existing) = runs_by_slot.get(&slot_epoch_ms).copied() {
                existing
            } else {
                snapshot.runs.push(RunRecord {
                    slot_epoch_ms,
                    per_database: std::collections::HashMap::new(),
                });
                let idx = snapshot.runs.len() - 1;
                runs_by_slot.insert(slot_epoch_ms, idx);
                idx
            };

            let run = &mut snapshot.runs[run_idx];
            run.per_database
                .insert(GLOBAL_EXECUTION_ROW_ID.to_string(), *status);
            for db_id in &snapshot.config.database_ids {
                run.per_database
                    .entry(db_id.clone())
                    .or_insert(*status);
            }
        }

        for run in &mut snapshot.runs {
            if !run.per_database.contains_key(GLOBAL_EXECUTION_ROW_ID) {
                let status = if run.per_database.values().any(|s| matches!(s, RunStatus::Failed)) {
                    RunStatus::Failed
                } else if run
                    .per_database
                    .values()
                    .any(|s| matches!(s, RunStatus::Success))
                {
                    RunStatus::Success
                } else {
                    RunStatus::Unknown
                };
                run.per_database
                    .insert(GLOBAL_EXECUTION_ROW_ID.to_string(), status);
            }
        }

        snapshot.runs.sort_by_key(|run| run.slot_epoch_ms);
        snapshot
    }

    fn derive_markers_from_snapshot(snapshot: &SchedulerSnapshot) -> Vec<(DateTime<Utc>, RunStatus)> {
        let mut markers = Vec::<(DateTime<Utc>, RunStatus)>::new();
        for run in &snapshot.runs {
            let Some(ts) = DateTime::<Utc>::from_timestamp_millis(run.slot_epoch_ms) else {
                continue;
            };
            let status = if run
                .per_database
                .values()
                .any(|s| matches!(s, RunStatus::Failed))
            {
                RunStatus::Failed
            } else if run
                .per_database
                .values()
                .any(|s| matches!(s, RunStatus::Success))
            {
                RunStatus::Success
            } else if run
                .per_database
                .values()
                .any(|s| matches!(s, RunStatus::Pending))
            {
                RunStatus::Pending
            } else {
                RunStatus::Unknown
            };
            markers.push((ts, status));
        }
        markers.sort_by_key(|(ts, _)| *ts);
        markers
    }

    fn floor_timestamp_to_slot(&self, ts: &DateTime<Utc>) -> DateTime<Utc> {
        let interval_ms = self.cadence_interval_minutes().max(1) * 60 * 1000;
        let ts_ms = ts.timestamp_millis();
        let floored_ms = ts_ms - ts_ms.rem_euclid(interval_ms);
        DateTime::<Utc>::from_timestamp_millis(floored_ms).unwrap_or(*ts)
    }

    fn choose_display_anchor(
        now: DateTime<Utc>,
        latest_slot_ts: Option<DateTime<Utc>>,
        interval_minutes: i64,
        window_count: usize,
    ) -> DateTime<Utc> {
        let Some(latest) = latest_slot_ts else {
            return now;
        };
        let interval = interval_minutes.max(1);
        let horizon_minutes = interval * window_count as i64;
        if now - latest > Duration::minutes(horizon_minutes) {
            latest
        } else {
            now
        }
    }

    fn compact_footer_field(value: &str, max_chars: usize) -> String {
        let single_line = value.replace('\n', " ");
        if single_line.chars().count() <= max_chars {
            return single_line;
        }
        let mut out = String::new();
        for ch in single_line.chars().take(max_chars.saturating_sub(1)) {
            out.push(ch);
        }
        out.push('…');
        out
    }

    fn trim_empty_time_columns(&mut self) {
        if self.state.rows.is_empty() || self.state.windows.is_empty() {
            return;
        }
        let slot_count = self.state.windows.len();
        let first_non_empty = (0..slot_count).find(|&idx| {
            self.state
                .rows
                .iter()
                .any(|row| row.slots.get(idx).is_some_and(|s| !matches!(s, RunStatus::Unknown)))
        });
        let Some(first) = first_non_empty else {
            return;
        };
        let last = (0..slot_count)
            .rfind(|&idx| {
                self.state
                    .rows
                    .iter()
                    .any(|row| row.slots.get(idx).is_some_and(|s| !matches!(s, RunStatus::Unknown)))
            })
            .unwrap_or(first);
        let desired_last = (last + FUTURE_LOOKAHEAD_SLOTS).min(slot_count.saturating_sub(1));
        if first == 0 && desired_last + 1 == slot_count {
            return;
        }

        self.state.windows = self.state.windows[first..=desired_last].to_vec();
        for row in &mut self.state.rows {
            row.slots = row.slots[first..=desired_last].to_vec();
        }
        self.state.selected_col = self.state.selected_col.saturating_sub(first);
        self.state.selected_col = self
            .state
            .selected_col
            .min(self.state.windows.len().saturating_sub(1));
    }
}
