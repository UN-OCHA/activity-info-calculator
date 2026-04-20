mod app;
mod services;
mod state;
mod ui;

use anyhow::Result;
use app::App;
use crossterm::event::{self, Event, KeyCode};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use dotenv::dotenv;
use std::io;
use std::time::Duration;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(io::stderr))
        .with(filter)
        .init();

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    stdout.execute(EnterAlternateScreen)?;

    let backend = ratatui::backend::CrosstermBackend::new(stdout);
    let mut terminal = ratatui::Terminal::new(backend)?;

    let mut app = App::new().await?;
    app.refresh_data().await?;

    let tick_rate = Duration::from_millis(200);
    let mut should_quit = false;
    while !should_quit {
        app.poll_refresh_task().await?;
        terminal.draw(|f| ui::render(f, &app))?;

        if event::poll(tick_rate)? {
            if let Event::Key(key) = event::read()? {
                if app.cron_editor_open {
                    match key.code {
                        KeyCode::Esc => app.close_cron_editor(),
                        KeyCode::Enter => {
                            app.apply_cron_editor();
                            if !app.cron_editor_open {
                                if let Err(err) = app.save_registration().await {
                                    app.state.message =
                                        format!("Failed to persist cron/config: {err}");
                                }
                            }
                        }
                        KeyCode::Backspace => app.cron_backspace(),
                        KeyCode::Left => app.cron_move_left(),
                        KeyCode::Right => app.cron_move_right(),
                        KeyCode::Char(ch) => app.cron_push_char(ch),
                        _ => {}
                    }
                    continue;
                }
                if app.logs_open {
                    match key.code {
                        KeyCode::Esc => app.close_logs(),
                        KeyCode::Down | KeyCode::Char('j') => app.logs_scroll_down(),
                        KeyCode::Up | KeyCode::Char('k') => app.logs_scroll_up(),
                        _ => {}
                    }
                    continue;
                }

                match key.code {
                    KeyCode::Char('q') => should_quit = true,
                    KeyCode::Char('r') => app.request_refresh(),
                    KeyCode::Down | KeyCode::Char('j') => app.next_row(),
                    KeyCode::Up | KeyCode::Char('k') => app.previous_row(),
                    KeyCode::Left | KeyCode::Char('h') => app.previous_column(),
                    KeyCode::Right | KeyCode::Char('l') => app.next_column(),
                    KeyCode::Char(' ') => app.toggle_selected_database(),
                    KeyCode::Char('d') | KeyCode::Delete => app.mark_selected_database_for_removal(),
                    KeyCode::Char('s') => app.save_registration().await?,
                    KeyCode::Char('c') => app.open_cron_editor(),
                    KeyCode::Char('p') => app.open_picker(),
                    KeyCode::Esc if app.picker_open => app.close_picker(),
                    KeyCode::Enter if app.picker_open => app.apply_picker(),
                    KeyCode::Enter => app.open_logs_for_selected_cell().await,
                    KeyCode::Char('a') => app.select_all(),
                    KeyCode::Char('n') => app.select_none(),
                    _ => {}
                }
            }
        }

        if app.should_auto_refresh() {
            app.request_refresh();
        }
    }

    disable_raw_mode()?;
    terminal.backend_mut().execute(LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}
