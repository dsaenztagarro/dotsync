//! The watch as a screen: what it copied and when, newest first, beside the
//! mappings it listens to. It draws what `watch::Listening` reports and adds
//! nothing to what the daemon does; a pipe gets the plain stream instead.

use std::time::{Duration, Instant};

use cli_ui::{Chrome, Focus, Hint, Lead, Styles, footer, render_chrome, truncate};
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::config::Config;
use crate::engine::Kind;
use crate::error::Result;
use crate::plan::plural;
use crate::ui::components::{change_mark, path_cell, truncate_middle, width};
use crate::ui::{Palette, tokens};
use crate::watch::{Happened, Listening};

use super::MappingView;
use super::view::{draw_title_meta, panel};

/// The body width from which the watched mappings fit beside the events.
const WATCHING_BESIDE_FROM: u16 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Copied,
    Removed,
    CopyFailed(String),
    WatchError(String),
}

/// One row of the events panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub time: String,
    pub what: What,
    /// The path as the configuration writes it; empty for a watch error.
    pub path: String,
    /// How many copies in a row this one row stands for.
    pub times: usize,
}

/// Everything the watch has reported since it started, newest first.
#[derive(Debug, Default)]
pub struct Log {
    pub rows: Vec<Row>,
    pub copied: usize,
    pub removed: usize,
    pub errors: usize,
}

impl Log {
    /// Adds a report. A file copied again right after itself is one row that
    /// counts its copies and carries the latest time.
    pub fn record(&mut self, time: &str, happened: Happened) {
        let (what, path) = match happened {
            Happened::Copied { src, .. } => {
                self.copied += 1;
                if let Some(first) = self.rows.first_mut()
                    && first.what == What::Copied
                    && first.path == src
                {
                    first.times += 1;
                    first.time = time.to_string();
                    return;
                }
                (What::Copied, src)
            }
            Happened::Removed { display, .. } => {
                self.removed += 1;
                (What::Removed, display)
            }
            Happened::CopyFailed { src, cause } => {
                self.errors += 1;
                (What::CopyFailed(cause), src)
            }
            Happened::WatchError { cause } => {
                self.errors += 1;
                (What::WatchError(cause), String::new())
            }
        };
        self.rows.insert(
            0,
            Row {
                time: time.to_string(),
                what,
                path,
                times: 1,
            },
        );
    }

    /// The counts as the events panel's title and the closing line spell them.
    fn counts(&self, removed: &str) -> Vec<String> {
        let mut parts = Vec::new();
        if self.copied > 0 {
            parts.push(format!("{} copied", self.copied));
        }
        if self.removed > 0 {
            parts.push(format!("{} {removed}", self.removed));
        }
        if self.errors > 0 {
            parts.push(format!("{} error{}", self.errors, plural(self.errors)));
        }
        parts
    }

    /// The lines left in the scrollback when the watch stops: what it did
    /// over how long, then every error, which must not scroll away unseen.
    pub fn closing(&self, mappings: usize, elapsed: Duration) -> Vec<String> {
        let minutes = elapsed.as_secs() / 60;
        let lasted = if minutes >= 60 {
            format!("{}h{}m", minutes / 60, minutes % 60)
        } else if minutes > 0 {
            format!("{minutes}m")
        } else {
            format!("{}s", elapsed.as_secs())
        };
        let mut line = format!("watch: {mappings} mapping{} for {lasted}", plural(mappings));
        let counts = self.counts("removed here (mirror kept)");
        if counts.is_empty() {
            line.push_str(" · nothing changed");
        } else {
            line.push_str(&format!(" · {}", counts.join(", ")));
        }
        let mut lines = vec![line];
        for row in self.rows.iter().rev() {
            match &row.what {
                What::WatchError(cause) => {
                    lines.push(format!("{}  watch error  {cause}", row.time));
                }
                What::CopyFailed(cause) => lines.push(format!(
                    "{}  {}  couldn't copy — {cause}",
                    row.time, row.path
                )),
                _ => {}
            }
        }
        lines
    }
}

fn now() -> String {
    jiff::Zoned::now().strftime("%H:%M:%S").to_string()
}

fn event_row(row: &Row, max: usize, palette: &Palette) -> Line<'static> {
    let error = palette.style(tokens::ERROR);
    let mut spans = vec![Span::styled(format!("{}  ", row.time), palette.muted())];
    let mark = match &row.what {
        What::Copied => Span::raw(" "),
        What::Removed => change_mark(Kind::Removed, palette),
        What::CopyFailed(_) | What::WatchError(_) => {
            Span::styled(palette.glyph(tokens::GLYPH_LEVEL_ERROR), error)
        }
    };
    let pad = 2usize.saturating_sub(mark.width());
    spans.push(mark);
    spans.push(Span::raw(" ".repeat(pad)));
    let used: usize = spans.iter().map(Span::width).sum();
    let room = max.saturating_sub(used);
    let tail: Vec<Span<'static>> = match &row.what {
        What::Copied if row.times > 1 => vec![Span::styled(
            format!("  copied ×{}", row.times),
            palette.muted(),
        )],
        What::Copied => vec![Span::styled("  copied", palette.muted())],
        What::Removed => vec![
            Span::styled("  removed here — ", palette.muted()),
            Span::styled("mirror kept", Style::default().add_modifier(Modifier::BOLD)),
        ],
        What::CopyFailed(cause) => vec![Span::styled(format!("  couldn't copy — {cause}"), error)],
        What::WatchError(cause) => {
            spans.push(Span::styled(
                "watch error",
                error.add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                format!("  {}", truncate(cause, room.saturating_sub(13), palette)),
                error,
            ));
            return Line::from(spans);
        }
    };
    let tail_width: usize = tail.iter().map(Span::width).sum();
    let style = match row.what {
        What::Removed => palette.change(Kind::Removed),
        _ => Style::default(),
    };
    // The outcome gives way whole before the path is cut.
    let keep_tail = width(&row.path) + tail_width <= room || room >= tail_width + 20;
    let path_room = if keep_tail {
        room.saturating_sub(tail_width)
    } else {
        room
    };
    spans.extend(path_cell(&row.path, path_room, style));
    if keep_tail {
        spans.extend(tail);
    }
    Line::from(spans)
}

/// Draws the watch: the header's state and clock, the events, and beside
/// them on a wide terminal the mappings listened to.
pub fn render(
    frame: &mut Frame,
    log: &Log,
    watching: &[MappingView],
    clock: &str,
    palette: &Palette,
) {
    let area = frame.area();
    let (round, half) = ("●", "◐");
    let trailing = if log.errors == 0 {
        vec![
            Span::styled(format!("{round} "), palette.style(tokens::NOTICE_SUCCESS)),
            Span::styled(format!("listening · {clock}"), palette.muted()),
        ]
    } else {
        vec![
            Span::styled(format!("{half} "), palette.warning()),
            Span::styled(
                format!(
                    "listening, {} error{} · {clock}",
                    log.errors,
                    plural(log.errors)
                ),
                palette.muted(),
            ),
        ]
    };
    let body = render_chrome(
        frame,
        area,
        Chrome {
            brand: "dotsync",
            title: "watch",
            context: None,
            trailing: Some(trailing),
            views: None,
            notification: None,
            hints: footer(
                &[Hint::fixed("ctrl+c", "stop")],
                Lead::None,
                Some(area.width as usize),
                palette,
            ),
        },
        palette,
    );
    if body.height < 3 || body.width < 10 {
        return;
    }

    let listened = watching.iter().filter(|view| !view.flags.invalid).count();
    let skipped = watching.len() - listened;
    let scope = watching
        .iter()
        .map(|view| width(&view.scope.label))
        .max()
        .unwrap_or(0)
        .min(12);
    let widest = watching
        .iter()
        .map(|view| width(&view.scope.path))
        .max()
        .unwrap_or(0);
    let beside = body.width >= WATCHING_BESIDE_FROM && !watching.is_empty();
    let mut meta = listened.to_string();
    if skipped > 0 {
        meta.push_str(&format!(" · {skipped} not watched"));
    }
    let side_width = if beside {
        let titled = " watching · ".len() + width(&meta) + 4;
        ((2 + scope + 2 + widest + 4).max(titled) as u16).min(body.width * 2 / 5)
    } else {
        0
    };

    // An error the events no longer show is pinned above them, so it never
    // scrolls away unseen.
    let is_error = |row: &Row| matches!(row.what, What::CopyFailed(_) | What::WatchError(_));
    let shown = (body.height as usize).saturating_sub(2);
    let gone: Vec<&Row> = log
        .rows
        .iter()
        .skip(shown.saturating_sub(5))
        .filter(|row| is_error(row))
        .take(3)
        .collect();
    let pinned = if log.rows.len() > shown && !gone.is_empty() && body.height >= 9 {
        gone.len() as u16 + 2
    } else {
        0
    };
    if pinned > 0 {
        let area = Rect {
            width: body.width - side_width,
            height: pinned,
            ..body
        };
        let block = panel("errors", Focus::Idle, palette);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        draw_title_meta(
            frame,
            area,
            "errors",
            &log.errors.to_string(),
            palette.muted(),
        );
        let lines: Vec<Line> = gone
            .iter()
            .map(|row| event_row(row, inner.width as usize, palette))
            .collect();
        frame.render_widget(Paragraph::new(lines), inner);
    }
    let events = Rect {
        y: body.y + pinned,
        width: body.width - side_width,
        height: ((log.rows.len().max(1) + 2) as u16).min(body.height - pinned),
        ..body
    };
    let block = panel("events", Focus::Idle, palette);
    let inner = block.inner(events);
    frame.render_widget(block, events);
    let counts = log.counts("removed");
    if !counts.is_empty() {
        draw_title_meta(
            frame,
            events,
            "events",
            &counts.join(" · "),
            palette.muted(),
        );
    }
    let lines: Vec<Line> = if log.rows.is_empty() {
        vec![Line::styled("nothing has changed yet", palette.muted())]
    } else {
        log.rows
            .iter()
            .take(inner.height as usize)
            .map(|row| event_row(row, inner.width as usize, palette))
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), inner);

    if beside {
        let side = Rect {
            x: body.x + events.width,
            width: side_width,
            height: ((watching.len() + 2) as u16).min(body.height),
            ..body
        };
        let block = panel("watching", Focus::Idle, palette);
        let inner = block.inner(side);
        frame.render_widget(block, side);
        draw_title_meta(frame, side, "watching", &meta, palette.muted());
        let invalid = palette.icons.invalid.trim_end().to_string();
        let room = (inner.width as usize).saturating_sub(2 + scope + 2);
        let rows: Vec<Line> = watching
            .iter()
            .take(inner.height as usize)
            .map(|view| {
                let (mark, label, path) = if view.flags.invalid {
                    (invalid.as_str(), palette.invalid(), palette.invalid())
                } else {
                    ("", palette.muted(), Style::default())
                };
                Line::from(vec![
                    Span::styled(format!("{mark:<2}"), palette.invalid()),
                    Span::styled(
                        format!(
                            "{:<w$}",
                            truncate(&view.scope.label, scope, palette),
                            w = scope + 2
                        ),
                        label,
                    ),
                    Span::styled(truncate_middle(&view.scope.path, room), path),
                ])
            })
            .collect();
        frame.render_widget(Paragraph::new(rows), inner);
    }
}

/// Shows the watch until the person stops it, and returns the lines that
/// stay in the scrollback.
pub fn run(config: &Config, palette: &Palette) -> Result<Vec<String>> {
    let mut listening = Listening::start(config)?;
    let watching: Vec<MappingView> = config.mappings().iter().map(MappingView::of).collect();
    let mut log = Log::default();
    for refusal in std::mem::take(&mut listening.refused) {
        log.record(&now(), refusal);
    }
    let started = Instant::now();
    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        loop {
            let clock = now();
            terminal.draw(|frame| render(frame, &log, &watching, &clock, palette))?;
            while event::poll(Duration::from_millis(0))? {
                if let Event::Key(key) = event::read()?
                    && key.kind == KeyEventKind::Press
                {
                    let stop = key.code == KeyCode::Char('q')
                        || (key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL));
                    if stop {
                        return Ok(());
                    }
                }
            }
            let Some(happened) = listening.next(Duration::from_millis(200)) else {
                return Ok(());
            };
            for one in happened {
                log.record(&now(), one);
            }
        }
    })();
    ratatui::restore();
    result.map(|()| log.closing(watching.len(), started.elapsed()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn copied(path: &str) -> Happened {
        Happened::Copied {
            src: path.to_string(),
            dest: format!("mirror/{path}"),
        }
    }

    fn drawn(log: &Log, width: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, 12)).unwrap();
        terminal
            .draw(|frame| render(frame, log, &[], "14:12:30", &Palette::plain()))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..12)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn a_file_copied_again_right_after_itself_is_one_row_that_counts() {
        let mut log = Log::default();
        log.record("14:02:40", copied("$A/init.lua"));
        log.record("14:03:41", copied("$A/init.lua"));
        log.record("14:05:12", copied("$A/oil.lua"));
        log.record("14:10:44", copied("$A/init.lua"));
        assert_eq!(log.copied, 4);
        let rows: Vec<(&str, &str, usize)> = log
            .rows
            .iter()
            .map(|row| (row.time.as_str(), row.path.as_str(), row.times))
            .collect();
        assert_eq!(
            rows,
            [
                ("14:10:44", "$A/init.lua", 1),
                ("14:05:12", "$A/oil.lua", 1),
                ("14:03:41", "$A/init.lua", 2),
            ]
        );
    }

    #[test]
    fn before_anything_changes_the_screen_says_so_and_that_it_is_listening() {
        let lines = drawn(&Log::default(), 80);
        assert!(lines[0].starts_with("dotsync  ›  watch"), "{}", lines[0]);
        assert!(lines[0].ends_with("● listening · 14:12:30"), "{}", lines[0]);
        assert!(lines[1].contains(" events "), "{}", lines[1]);
        assert!(lines[2].contains("nothing has changed yet"), "{}", lines[2]);
        assert!(lines[11].contains("ctrl+c") && lines[11].contains("stop"));
    }

    #[test]
    fn the_watch_footer_is_one_ribbon_naming_the_key_that_stops_it() {
        let footer = drawn(&Log::default(), 80).pop().unwrap();
        let open = tokens::GLYPH_RIBBON_OPEN.ascii;
        let close = tokens::GLYPH_RIBBON_CLOSE.ascii;
        assert!(footer.trim_start().starts_with(open), "{footer}");
        assert!(footer.ends_with(close), "{footer}");
        assert_eq!(footer.matches(open).count(), 1, "{footer}");
        assert!(footer.contains("ctrl+c") && footer.contains("stop"));
    }

    #[test]
    fn the_events_are_newest_first_and_a_removal_says_the_mirror_was_kept() {
        let mut log = Log::default();
        log.record("14:04:39", copied("$A/init.lua"));
        log.record(
            "14:07:30",
            Happened::Removed {
                path: "/a/old.lua".to_string(),
                display: "$A/old.lua".to_string(),
            },
        );
        log.record(
            "14:09:01",
            Happened::WatchError {
                cause: "too many open files".to_string(),
            },
        );
        let lines = drawn(&log, 90);
        assert!(
            lines[0].ends_with("◐ listening, 1 error · 14:12:30"),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].contains(" events · 1 copied · 1 removed · 1 error "),
            "{}",
            lines[1]
        );
        assert!(
            lines[2].contains("14:09:01  x watch error  too many open files"),
            "{}",
            lines[2]
        );
        assert!(
            lines[3].contains("14:07:30  - $A/old.lua  removed here — mirror kept"),
            "{}",
            lines[3]
        );
        assert!(
            lines[4].contains("14:04:39    $A/init.lua  copied"),
            "{}",
            lines[4]
        );
    }

    #[test]
    fn an_error_the_events_no_longer_show_is_pinned_above_them() {
        let mut log = Log::default();
        log.record(
            "14:09:01",
            Happened::WatchError {
                cause: "too many open files".to_string(),
            },
        );
        for at in 0..30 {
            log.record(&format!("15:00:{at:02}"), copied(&format!("$A/file-{at}")));
        }
        let lines = drawn(&log, 90);
        assert!(lines[1].contains(" errors · 1 "), "{}", lines[1]);
        assert!(lines[2].contains("14:09:01  x watch error"), "{}", lines[2]);
        assert!(
            lines[4].contains(" events · 30 copied · 1 error "),
            "{}",
            lines[4]
        );
        assert!(lines[5].contains("15:00:29"), "{}", lines[5]);
    }

    #[test]
    fn stopping_leaves_what_it_did_and_every_error_in_the_scrollback() {
        let mut log = Log::default();
        log.record("14:04:39", copied("$A/init.lua"));
        log.record(
            "14:09:01",
            Happened::WatchError {
                cause: "too many open files".to_string(),
            },
        );
        assert_eq!(
            log.closing(26, Duration::from_secs(600)),
            [
                "watch: 26 mappings for 10m · 1 copied, 1 error",
                "14:09:01  watch error  too many open files",
            ]
        );
        assert_eq!(
            Log::default().closing(1, Duration::from_secs(5)),
            ["watch: 1 mapping for 5s · nothing changed"]
        );
    }
}
