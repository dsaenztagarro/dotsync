//! The loop that owns the terminal: it draws the app, hands it keys, and
//! carries out the effects it returns through the session.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cli_ui::{Level, Notification};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};

use crate::error::{ConfigError, Error, Result};
use crate::paths;
use crate::ui::Palette;

use super::app::{App, Applied, Effect, Failure, Mode};
use super::reader::{Done, Job, Reader};
use super::{Request, Session, view};

/// How long the loop waits for a content difference it has just asked for
/// before drawing, so a file of ordinary size never flashes a loading line.
const SETTLE: Duration = Duration::from_millis(40);
/// How often the loop looks for keys while nothing is on its way.
const IDLE: Duration = Duration::from_millis(250);
/// How often it looks while a read or a difference is on its way, which is
/// how soon what arrives is drawn.
const BUSY: Duration = Duration::from_millis(30);
/// How long each frame of the loading spinner stays up.
const SPIN: Duration = Duration::from_millis(100);

/// Shows the cockpit until the person quits, and returns the one line that
/// stays in the scrollback. The screen opens before anything is read.
pub fn run(session: Session, fetch: bool) -> Result<String> {
    let session = Arc::new(session);
    let mut app = App::waiting(session.pending());
    let reader = Reader::start(Arc::clone(&session));
    let mut reads = Reads::default();
    reads.ask(&reader, &mut app, fetch, Purpose::First);
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, &session, &reader, &mut reads, &mut app);
    ratatui::restore();
    result?;
    match reads.first_error.take() {
        Some(error) if !app.landed => Err(error),
        _ => Ok(app.exit_line()),
    }
}

/// Why a read was asked for, which decides what its arrival says.
#[derive(Clone, Copy, Default)]
enum Purpose {
    #[default]
    First,
    Refresh {
        fetch: bool,
    },
    AfterApply,
}

/// The reads asked of the reader; only the newest one's answer is used.
#[derive(Default)]
struct Reads {
    asked: u64,
    purpose: Purpose,
    /// Why the first read failed, reported on exit if no read ever landed.
    first_error: Option<Error>,
    reader_stopped: bool,
}

impl Reads {
    fn ask(&mut self, reader: &Reader, app: &mut App, fetch: bool, purpose: Purpose) {
        self.asked += 1;
        self.purpose = purpose;
        app.loading = true;
        if !reader.ask(Job::Read {
            generation: self.asked,
            fetch,
        }) {
            self.stopped(app);
        }
    }

    fn stopped(&mut self, app: &mut App) {
        self.reader_stopped = true;
        app.fail("the reader stopped before it answered");
    }

    fn land(&mut self, app: &mut App, done: Done) {
        match done {
            Done::Read { generation, .. } if generation != self.asked => {}
            Done::Read {
                result: Ok(snapshot),
                ..
            } => {
                app.replace(*snapshot);
                if let Purpose::Refresh { fetch } = self.purpose {
                    app.notify(
                        Level::Info,
                        if fetch {
                            "fetched and read again"
                        } else {
                            "read again"
                        },
                    );
                }
            }
            Done::Read {
                result: Err(error), ..
            } => {
                app.fail(error.to_string());
                if !app.landed {
                    self.first_error = Some(error);
                }
            }
            Done::Diff { ask, diff } => app.diff_ready(&ask, diff),
            Done::Settled { generation, .. } if generation != self.asked => {}
            Done::Settled { drift, .. } => app.settle(*drift),
        }
    }

    /// Hands the app everything that has come back, after asking for the
    /// content difference the cursor wants.
    fn pump(&mut self, reader: &Reader, app: &mut App) {
        if self.reader_stopped {
            return;
        }
        let patience = match app.wanted_diff() {
            Some(ask) => {
                if !reader.ask(Job::Diff(ask)) {
                    return self.stopped(app);
                }
                SETTLE
            }
            None => Duration::ZERO,
        };
        match reader.take(patience) {
            Some(done) => {
                for done in done {
                    self.land(app, done);
                }
            }
            None => self.stopped(app),
        }
    }
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    session: &Session,
    reader: &Reader,
    reads: &mut Reads,
    app: &mut App,
) -> Result<()> {
    let mut shown: Option<(u64, Instant)> = None;
    let started = Instant::now();
    loop {
        reads.pump(reader, app);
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
        app.tick = (started.elapsed().as_millis() / SPIN.as_millis()) as usize;
        terminal.draw(|frame| view::render(frame, app, &session.palette))?;
        let busy = app.loading || app.diff_pending() || app.settling();
        if !event::poll(if busy && !reads.reader_stopped {
            BUSY
        } else {
            IDLE
        })? {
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
            Some(Effect::Apply(requests)) => {
                apply(session, app, &requests);
                reads.ask(reader, app, false, Purpose::AfterApply);
            }
            Some(Effect::Refresh { fetch }) => {
                reads.ask(reader, app, fetch, Purpose::Refresh { fetch });
            }
            None => {}
        }
    }
}

/// Writes what was confirmed and says what happened; the read that shows the
/// result is the caller's to ask for.
fn apply(session: &Session, app: &mut App, requests: &[Request]) {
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
        for (row, error) in &report.failures {
            let (cause, advice) = error.report();
            applied.failures.push(Failure {
                path: paths::tilde(&row.change.display, env),
                cause,
                advice,
            });
        }
        applied.hooks.extend(report.hooks);
    }
    let left: Vec<String> = std::mem::take(&mut app.left_alone)
        .into_iter()
        .map(|(lean, count)| format!("{count} {}", lean.word()))
        .collect();
    if applied.clean() {
        let said = format!(
            "{} file{} written: {}",
            applied.written,
            crate::plan::plural(applied.written),
            by_direction.join(", ")
        );
        let said = Notification::new(Level::Success, said);
        app.show(if left.is_empty() {
            said
        } else {
            said.cause(format!("{} left alone", left.join(", ")))
        });
    } else {
        app.notify(Level::Warning, applied.sentence());
        app.mode = Mode::Done(applied);
    }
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
    use crate::drift::Lean;

    fn apply_everything(session: &Session, app: &mut App) {
        press(app, "A");
        let Some(Effect::Apply(requests)) = press(app, "y") else {
            panic!("y did not apply");
        };
        apply(session, app, &requests);
    }

    /// Pumps the reader as the loop does until no read is in flight.
    fn until_landed(reads: &mut Reads, reader: &Reader, app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.loading {
            assert!(Instant::now() < deadline, "the read never landed");
            reads.pump(reader, app);
        }
    }

    #[test]
    fn a_key_is_answered_while_a_read_is_in_flight_and_the_read_lands_after() {
        let world = World::new();
        world.write("local/zshrc", "x");
        let session = Arc::new(world.session("status"));
        let mut app = App::waiting(session.pending());
        let reader = Reader::start(Arc::clone(&session));
        let mut reads = Reads::default();
        reads.ask(&reader, &mut app, false, Purpose::First);

        assert_eq!(press(&mut app, "j"), None);
        assert_eq!(press(&mut app, "q"), Some(Effect::Quit));
        until_landed(&mut reads, &reader, &mut app);

        assert!(app.landed);
        assert_eq!(app.visible().len(), 1);
        assert!(
            app.notification.is_none(),
            "the first read lands without a notice"
        );
    }

    #[test]
    fn a_row_only_the_mirrors_history_classifies_is_listed_first_and_takes_its_lean_after() {
        use crate::repo::tests::run;
        let world = World::new();
        let mirror = world.at("mirror");
        run(&mirror, &["init", "-q", "-b", "main"]);
        world.write("mirror/f", "v1\n");
        run(&mirror, &["add", "."]);
        run(&mirror, &["commit", "-q", "-m", "v1"]);
        world.write("mirror/f", "v2\n");
        run(&mirror, &["commit", "-q", "-am", "v2"]);
        world.write("local/f", "v1\n");

        let session = Arc::new(world.session("status"));
        let mut app = App::waiting(session.pending());
        let reader = Reader::start(Arc::clone(&session));
        let mut reads = Reads::default();
        reads.ask(&reader, &mut app, false, Purpose::First);
        let reason = |app: &App| app.snapshot.drift.as_ref().unwrap().rows[0].reason;

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        while !matches!(seen.last(), Some(Some(Lean::Pull))) {
            assert!(Instant::now() < deadline, "the history never answered");
            for done in reader.take(BUSY).expect("the reader runs") {
                let settles = matches!(done, Done::Settled { .. });
                reads.land(&mut app, done);
                if settles {
                    seen.push(Some(app.snapshot.drift.as_ref().unwrap().rows[0].lean));
                } else if app.landed && seen.is_empty() {
                    assert_eq!(
                        reason(&app),
                        "never synced here; reading the mirror's history"
                    );
                    assert!(app.settling());
                    seen.push(None);
                }
            }
        }
        assert_eq!(seen, [None, Some(Lean::Pull)]);
        assert_eq!(reason(&app), "this machine holds an earlier commit of it");
        assert!(!app.settling());
    }

    #[test]
    fn only_the_newest_read_asked_for_lands() {
        let world = World::new();
        world.write("local/zshrc", "x");
        let session = world.session("status");
        let mut app = App::waiting(session.pending());
        let reader = Reader::stopped();
        let mut reads = Reads {
            asked: 2,
            ..Reads::default()
        };

        reads.land(
            &mut app,
            Done::Read {
                generation: 1,
                result: session.snapshot(false).map(Box::new),
            },
        );
        assert!(app.loading, "an outdated read is dropped");
        reads.land(
            &mut app,
            Done::Read {
                generation: 2,
                result: session.snapshot(false).map(Box::new),
            },
        );
        assert!(app.landed);
        drop(reader);
    }

    #[test]
    fn a_reader_that_stopped_shows_its_cause_never_an_empty_list() {
        let world = World::new();
        let session = world.session("status");
        let mut app = App::waiting(session.pending());
        let mut reads = Reads::default();

        reads.ask(&Reader::stopped(), &mut app, false, Purpose::First);

        assert!(!app.loading);
        let failure = app.failure.as_ref().expect("a failure, not an empty list");
        assert_eq!(failure.reason, "the reader stopped before it answered");
        assert_eq!(failure.retry_key, "R");
    }

    #[test]
    fn a_first_read_that_fails_is_the_error_the_command_exits_with() {
        let world = World::new();
        let session = world.session("status");
        let mut app = App::waiting(session.pending());
        let mut reads = Reads {
            asked: 1,
            ..Reads::default()
        };
        reads.land(
            &mut app,
            Done::Read {
                generation: 1,
                result: Err(Error::Message("mirror: Permission denied".to_string())),
            },
        );
        assert_eq!(
            app.failure.as_ref().unwrap().reason,
            "mirror: Permission denied"
        );
        assert!(reads.first_error.is_some());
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
