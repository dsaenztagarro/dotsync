//! The loop that owns the terminal: it draws the app, hands it keys, and
//! carries out the effects it returns through the session.

use std::time::{Duration, Instant};

use cli_ui::Level;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};

use crate::error::{ConfigError, Result};
use crate::paths;
use crate::ui::Palette;

use super::app::{App, Applied, Effect, Failure, Mode};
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
    let env = session.config.env();
    let mut applied = Applied::default();
    let mut by_direction = Vec::new();
    for request in requests {
        let report = session.apply(&app.snapshot, request);
        let mut line = report.summary(request.direction);
        if let Some(backup) = &report.backup {
            line.push_str(&format!(", backup {}", paths::tilde(backup, env)));
        }
        app.applied.push(line);
        applied.asked += request.rows.len();
        if report.changed() > 0 {
            applied.written += report.changed();
            let verb = match request.direction {
                crate::config::Direction::Push => "pushed",
                crate::config::Direction::Pull => "pulled",
            };
            by_direction.push(format!("{} {verb}", report.changed()));
        }
        for (path, error) in &report.failures {
            let (cause, advice) = error.report();
            applied.failures.push(Failure {
                path: paths::tilde(path, env),
                cause,
                advice,
            });
        }
        applied.hooks.extend(report.hooks);
    }
    match session.snapshot(false) {
        Ok(snapshot) => app.replace(snapshot),
        Err(error) => app.fail(error.to_string()),
    }
    let left: Vec<String> = std::mem::take(&mut app.left_alone)
        .into_iter()
        .map(|(lean, count)| format!("{count} {}", lean.word()))
        .collect();
    if applied.clean() {
        let mut said = format!(
            "{} file{} written: {}",
            applied.written,
            crate::plan::plural(applied.written),
            by_direction.join(", ")
        );
        if !left.is_empty() {
            said.push_str(&format!(" — {} left alone", left.join(", ")));
        }
        app.notify(Level::Success, said);
    } else {
        app.notify(Level::Warning, applied.sentence());
        app.mode = Mode::Done(applied);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cockpit::app::tests::{World, press};

    fn apply_everything(session: &Session, app: &mut App) {
        press(app, "A");
        let Some(Effect::Apply(requests)) = press(app, "y") else {
            panic!("y did not apply");
        };
        apply(session, app, &requests).unwrap();
    }

    #[test]
    fn a_clean_apply_returns_to_the_list_with_one_notice() {
        let world = World::new();
        world.write("local/zshrc", "x");
        let (session, mut app) = world.app("push");
        apply_everything(&session, &mut app);
        assert_eq!(app.mode, Mode::List);
        let said = &app.notification.as_ref().unwrap().text;
        assert_eq!(said, "1 file written: 1 pushed");
    }

    #[test]
    fn a_hook_that_fails_holds_the_screen_with_what_it_printed() {
        let world = World::new();
        world.write("local/zshrc", "x");
        let session = world.configured(
            "push",
            "hooks = { post_push = \"echo broke >&2; exit 3\" }\n",
        );
        let mut app = App::new(session.snapshot(false).unwrap());
        apply_everything(&session, &mut app);
        let Mode::Done(applied) = &app.mode else {
            panic!("the result is not held: {:?}", app.mode);
        };
        assert_eq!(applied.sentence(), "wrote 1 of 1 file — 1 hook failed");
        assert!(applied.hooks[0].stderr.contains("broke"));
        press(&mut app, "x");
        assert_eq!(app.mode, Mode::List);
    }
}
