use crate::app::App;
use chrono::Local;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

pub fn render(frame: &mut Frame<'_>, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(5),
            Constraint::Length(4),
        ])
        .split(frame.area());

    let local_tz = Local::now().format("%Z").to_string();
    let refresh_state = if let Some(frame) = app.refresh_spinner_char() {
        format!("Refreshing {frame}")
    } else {
        "Idle".to_string()
    };
    let top_text = format!(
        "Cadence: {}\nLast refresh: {} ({}) | Selected: {}/{} | Refresh: {}",
        app.state.cadence,
        app.state
            .last_refresh
            .map(|ts| ts.with_timezone(&Local).to_rfc3339())
            .unwrap_or_else(|| "-".to_string()),
        local_tz,
        app.state.rows.iter().filter(|row| row.is_selected).count(),
        app.state.rows.len(),
        refresh_state
    );
    let top = Paragraph::new(top_text)
        .style(Style::default().fg(Color::Cyan))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("aic_scheduler ")
                .title(" Overview "),
        );
    frame.render_widget(top, layout[0]);

    let mut header_cells = vec![Cell::from("DB"), Cell::from("Reg"), Cell::from("Sel")];
    for window in &app.state.windows {
        header_cells.push(Cell::from(
            window
                .slot_start
                .with_timezone(&Local)
                .format("%H:%M")
                .to_string(),
        ));
    }
    let header = Row::new(header_cells).style(
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    );

    let rows = app.state.rows.iter().enumerate().map(|(idx, row)| {
        let row_marker = if row.database_id == "__cloudflare_worker_executions__" {
            "◉"
        } else if row.is_registered {
            "●"
        } else {
            "○"
        };
        let db_label = format!("{row_marker} {} ({})", row.database_name, row.database_id);
        let mut cells = vec![
            Cell::from(db_label),
            Cell::from(if row.is_registered { "Y" } else { "N" }),
            Cell::from(if row.is_selected { "*" } else { "" }),
        ];
        let row_selected = idx == app.state.selected_row;
        for (col_idx, status) in row.slots.iter().enumerate() {
            let mut style = match status {
                crate::state::RunStatus::Success => Style::default().fg(Color::Green),
                crate::state::RunStatus::Failed => Style::default().fg(Color::Red),
                crate::state::RunStatus::Pending => Style::default().fg(Color::Yellow),
                crate::state::RunStatus::Unknown => Style::default().fg(Color::DarkGray),
            };
            if row_selected {
                style = style.add_modifier(Modifier::BOLD);
            }
            if row_selected && col_idx == app.state.selected_col {
                style = style
                    .bg(Color::Rgb(40, 40, 55))
                    .add_modifier(Modifier::REVERSED);
            }
            cells.push(Cell::from(status.symbol()).style(style));
        }
        let base_style = if row_selected {
            Style::default()
                .fg(Color::White)
                .bg(Color::Rgb(24, 24, 36))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        Row::new(cells).style(base_style)
    });

    let mut widths = vec![
        Constraint::Length(38),
        Constraint::Length(4),
        Constraint::Length(4),
    ];
    widths.extend(std::iter::repeat_n(
        Constraint::Length(5),
        app.state.windows.len(),
    ));

    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Database execution matrix (local time) "),
        )
        .column_spacing(1);
    frame.render_widget(table, layout[1]);

    let footer_text = "q quit | r refresh | enter logs | c cron editor | j/k/arrows navigate | <space> toggle | d/del remove row | p picker | a all | n none | s save";
    let footer = Paragraph::new(footer_text)
        .style(Style::default().fg(Color::DarkGray))
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {}", app.state.message)),
        );
    frame.render_widget(footer, layout[2]);

    if app.picker_open {
        render_picker(frame, app);
    }
    if app.cron_editor_open {
        render_cron_editor(frame, app);
    }
    if app.logs_open {
        render_logs(frame, app);
    }
}

fn render_picker(frame: &mut Frame<'_>, app: &App) {
    let area = centered_rect(70, 70, frame.area());
    frame.render_widget(Clear, area);

    let visible_rows = area.height.saturating_sub(3) as usize;
    let total = app.picker_rows.len();
    let start = if total <= visible_rows {
        0
    } else {
        app.picker_index
            .saturating_sub(visible_rows.saturating_sub(1))
            .min(total - visible_rows)
    };
    let end = (start + visible_rows).min(total);

    let picker_rows = app.picker_rows[start..end]
        .iter()
        .enumerate()
        .map(|(local_idx, row)| {
            let idx = start + local_idx;
            let marker = if row.2 { "[x]" } else { "[ ]" };
            let mut style = Style::default().fg(Color::Gray);
            if idx == app.picker_index {
                style = style
                    .fg(Color::White)
                    .bg(Color::Rgb(24, 24, 36))
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD);
            }
            Row::new(vec![
                Cell::from(marker),
                Cell::from(row.1.clone()),
                Cell::from(row.0.clone()),
            ])
            .style(style)
        });

    let picker = Table::new(
        picker_rows,
        [
            Constraint::Length(4),
            Constraint::Percentage(40),
            Constraint::Percentage(60),
        ],
    )
    .block(Block::default().borders(Borders::ALL).title(format!(
        " Register HPC.tools databases (space toggle, enter apply, esc close) {}/{} ",
        end.min(total),
        total
    )))
    .column_spacing(1);
    frame.render_widget(picker, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn render_cron_editor(frame: &mut Frame<'_>, app: &App) {
    let area = centered_rect(70, 30, frame.area());
    frame.render_widget(Clear, area);

    let input_line = app.cron_input.clone();
    let prompt = if let Some(err) = &app.cron_error {
        format!(
            "Cron expression (5 fields). {}\n\n{}\n\n[enter apply] [esc cancel]",
            err, input_line
        )
    } else {
        format!(
            "Cron expression (5 fields).\n\n{}\n\n[enter apply] [esc cancel]",
            input_line
        )
    };

    let dialog = Paragraph::new(prompt)
        .style(Style::default().fg(Color::White))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Cron Editor "),
        );
    frame.render_widget(dialog, area);

    // Put the terminal cursor at the current cron editor caret position.
    // Layout within the block:
    // - border takes 1 column/row
    // - input sits on the third inner line ("...\n\n<input>")
    let cursor_x = area.x + 1 + app.cron_cursor as u16;
    let cursor_y = area.y + 3;
    frame.set_cursor_position((cursor_x, cursor_y));
}

fn render_logs(frame: &mut Frame<'_>, app: &App) {
    let area = centered_rect(88, 75, frame.area());
    frame.render_widget(Clear, area);

    let visible_lines = area.height.saturating_sub(2) as usize;
    let start = app
        .logs_scroll
        .min(app.logs_lines.len().saturating_sub(visible_lines.max(1)));
    let end = (start + visible_lines).min(app.logs_lines.len());
    let body = if start < end {
        app.logs_lines[start..end].join("\n")
    } else {
        "No logs.".to_string()
    };
    let title = if app.logs_title.is_empty() {
        "Execution logs (j/k scroll, esc close)".to_string()
    } else {
        format!("{} (j/k scroll, esc close)", app.logs_title)
    };
    let dialog = Paragraph::new(body)
        .style(Style::default().fg(Color::White))
        .wrap(Wrap { trim: false })
        .block(Block::default().borders(Borders::ALL).title(title));
    frame.render_widget(dialog, area);
}
