//! The loop that owns the terminal: it draws the app, hands it keys, and
//! carries out the effects it returns through the session.

use std::time::{Duration, Instant};

use cli_ui::Level;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};

use crate::error::{ConfigError, Result};
use crate::paths;
use crate::ui::Palette;

use super::app::{App, Effect};
use super::{Request, Session, view};

/// Shows the cockpit until the person quits, and returns the one line that
/// stays in the scrollback.
pub fn run(session: &Session, fetch: bool) -> Result<String> {
    let mut app = App::new(session.snapshot(fetch)?);
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, session, &mut app);
    ratatui::restore();
    result.map(|()| app.exit_line())
}

fn event_loop(terminal: &mut DefaultTerminal, session: &Session, app: &mut App) -> Result<()> {
    let mut shown: Option<(u64, Instant)> = None;
    loop {
        match (&app.notification, shown) {
            (None, _) => shown = None,
            (Some(_), Some((seq, _))) if seq != app.notified => {
                shown = Some((app.notified, Instant::now()));
            }
            (Some(_), None) => shown = Some((app.notified, Instant::now())),
            (Some(notification), Some((_, since))) => {
                if notification.is_expired(since.elapsed()) {
                    app.notification = None;
                }
            }
        }
        terminal.draw(|frame| view::render(frame, app, &session.palette))?;
        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match app.on_key(key) {
            Some(Effect::Quit) => return Ok(()),
            Some(Effect::Apply(requests)) => apply(session, app, &requests)?,
            Some(Effect::Refresh { fetch }) => {
                app.loading = true;
                terminal.draw(|frame| view::render(frame, app, &session.palette))?;
                match session.snapshot(fetch) {
                    Ok(snapshot) => {
                        app.replace(snapshot);
                        app.notify(
                            Level::Info,
                            if fetch {
                                "fetched and read again"
                            } else {
                                "read again"
                            },
                        );
                    }
                    Err(error) => app.fail(error.to_string()),
                }
            }
            None => {}
        }
    }
}

fn apply(session: &Session, app: &mut App, requests: &[Request]) -> Result<()> {
    let mut said = Vec::new();
    let mut level = Level::Success;
    for request in requests {
        let report = session.apply(&app.snapshot, request);
        let summary = report.summary(request.direction);
        app.applied.push(summary.clone());
        said.push(summary);
        if let Some((path, error)) = report.failures.first() {
            level = Level::Error;
            said.push(format!("{path}: {}", error.message()));
        } else if let Some(hook) = report.hooks.iter().find(|hook| !hook.succeeded) {
            level = Level::Warning;
            said.push(format!("hook failed: {} — {}", hook.command, hook.stderr));
        }
        if let Some(backup) = &report.backup {
            said.push(format!(
                "backup {}",
                paths::tilde(backup, session.config.env())
            ));
        }
    }
    match session.snapshot(false) {
        Ok(snapshot) => app.replace(snapshot),
        Err(error) => app.fail(error.to_string()),
    }
    app.notify(level, said.join(" · "));
    Ok(())
}

/// A configuration that cannot be used takes the whole screen until the
/// person leaves it.
pub fn run_blocking(error: &ConfigError, palette: &Palette) -> std::io::Result<()> {
    let mut terminal = ratatui::init();
    let result = (|| loop {
        terminal.draw(|frame| view::render_blocking_error(frame, error, palette))?;
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter)
            {
                return Ok(());
            }
            if key.code == KeyCode::Char('c') {
                return Ok(());
            }
        }
    })();
    ratatui::restore();
    result
}
