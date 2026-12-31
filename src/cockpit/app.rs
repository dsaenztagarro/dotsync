//! The cockpit's state and what each key does to it. Nothing here touches
//! the terminal or writes a file: a key that would write returns an
//! [`Effect`], and the loop that owns the session carries it out.

use std::collections::{BTreeSet, HashMap};

use cli_ui::{Hint, Level, Move, Notification, PanelFailure, Scroll, SearchBox};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::Direction;
use crate::drift::{Drift, DriftRow, Lean};
use crate::engine::Kind;
use crate::plan::{self, Row};
use crate::textdiff::{self, FileDiff};

use super::{MappingView, Request, Snapshot, directed, reversed};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The Differences view of `status`: files by the way they lean.
    Drift,
    /// The Differences view of a `push` or a `pull`: what the run would do.
    Changes,
    Mappings,
    Config,
}

impl Tab {
    pub fn word(self) -> &'static str {
        match self {
            Tab::Drift | Tab::Changes => "differences",
            Tab::Mappings => "mappings",
            Tab::Config => "config",
        }
    }

    fn slot(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    List,
    /// The body replaced by the selected row's full detail, seen through a
    /// window that carries no cursor.
    Describe {
        scroll: Scroll,
    },
    /// The key list.
    Keys,
    /// Waiting for `y` before anything is written.
    Confirm {
        requests: Vec<Request>,
        sentence: String,
        /// Rows chosen that lean neither way, by lean, which the apply leaves alone.
        left: Vec<(Lean, usize)>,
    },
    /// An apply that did not go cleanly, held until a key is pressed.
    Done(Applied),
}

/// What an apply left for the person to read: each write and each hook that
/// failed, and the hooks that ran beside them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    pub asked: usize,
    pub written: usize,
    pub failures: Vec<Failure>,
    pub hooks: Vec<crate::hook::Outcome>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub path: String,
    pub cause: String,
    pub advice: Option<&'static str>,
}

impl Applied {
    pub fn failed_hooks(&self) -> usize {
        self.hooks.iter().filter(|hook| !hook.succeeded).count()
    }

    pub fn clean(&self) -> bool {
        self.failures.is_empty() && self.failed_hooks() == 0
    }

    /// One sentence: how much of what was asked got written, and what failed.
    pub fn sentence(&self) -> String {
        let plural = crate::plan::plural;
        let mut said = format!(
            "wrote {} of {} file{}",
            self.written,
            self.asked,
            plural(self.asked)
        );
        let mut failed = Vec::new();
        if !self.failures.is_empty() {
            failed.push(format!("{} failed", self.failures.len()));
        }
        if self.failed_hooks() > 0 {
            failed.push(format!(
                "{} hook{} failed",
                self.failed_hooks(),
                plural(self.failed_hooks())
            ));
        }
        if !failed.is_empty() {
            said.push_str(&format!(" — {}", failed.join(" · ")));
        }
        said
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Quit,
    Apply(Vec<Request>),
    /// Read everything again; `fetch` asks the mirror's remote first.
    Refresh {
        fetch: bool,
    },
}

/// One line of the Config view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLine {
    /// The blank row between two sections.
    Gap,
    Heading(&'static str),
    Pair(String, String),
}

/// What the cursor is on.
pub enum Selected<'a> {
    Change(&'a Row),
    Drift(&'a DriftRow),
    Mapping(&'a MappingView),
    None,
}

pub struct App {
    pub snapshot: Snapshot,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    cursors: [usize; 4],
    /// Each view's window onto its rows, kept between frames so that moving
    /// inside it moves the cursor and not the list (ADR 0020).
    windows: [Scroll; 4],
    /// Rows ticked for the next apply, by the path they write.
    pub ticked: BTreeSet<String>,
    pub search: SearchBox,
    pub mode: Mode,
    /// Whether the pane that follows the cursor is drawn.
    pub preview: bool,
    pub notification: Option<Notification>,
    /// A read is in flight: the views show that, never the last read's rows
    /// as though they were current.
    pub loading: bool,
    /// Which frame a read in flight draws. The terminal loop advances it, so
    /// drawing stays a function of this state.
    pub tick: usize,
    /// The last read failed, with why and the key that tries again. The
    /// views show this instead of rows, never an empty list.
    pub failure: Option<PanelFailure>,
    /// Bumped with each notification, so the loop can time the newest.
    pub notified: u64,
    /// What this session applied, for the line left behind on exit.
    pub applied: Vec<String>,
    /// Rows the confirmed apply leaves alone, by lean, for its notice.
    pub left_alone: Vec<(Lean, usize)>,
    /// Whether any read has landed; before the first one there is nothing to
    /// summarise on exit.
    pub landed: bool,
    /// Bumped by each snapshot, so a content difference read for an earlier
    /// one is never shown against this one.
    generation: u64,
    diffs: HashMap<(String, String), FileDiff>,
    /// The content difference asked for and not yet back.
    asked: Option<(String, String)>,
    /// The last key was a `g` that waits for the key it prefixes.
    after_g: bool,
}

/// The distance a key moves the cursor, or the full view's window: one row,
/// half a page, a page, or to an end. A page is the rows in view, and the
/// ctrl chords are matched before any plain key so that none of them acts as
/// the letter it is held with (ADR 0020).
fn motion(key: KeyEvent) -> Option<Move> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match (key.code, ctrl) {
        (KeyCode::Char('d'), true) => Some(Move::HalfPageDown),
        (KeyCode::Char('u'), true) => Some(Move::HalfPageUp),
        (KeyCode::Char('f'), true) | (KeyCode::PageDown, _) => Some(Move::PageDown),
        (KeyCode::Char('b'), true) | (KeyCode::PageUp, _) => Some(Move::PageUp),
        (KeyCode::Char('j'), false) | (KeyCode::Down, _) => Some(Move::Down),
        (KeyCode::Char('k'), false) | (KeyCode::Up, _) => Some(Move::Up),
        (KeyCode::Char('G'), false) | (KeyCode::End, _) => Some(Move::Last),
        (KeyCode::Home, _) => Some(Move::First),
        _ => None,
    }
}

/// A content difference the cursor wants, to be read away from the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffAsk {
    pub old: Option<String>,
    pub new: Option<String>,
    generation: u64,
}

impl DiffAsk {
    fn key(&self) -> (String, String) {
        (
            self.old.clone().unwrap_or_default(),
            self.new.clone().unwrap_or_default(),
        )
    }

    pub fn read(&self) -> FileDiff {
        textdiff::file_diff(self.old.as_deref(), self.new.as_deref(), 3)
    }
}

impl App {
    pub fn new(snapshot: Snapshot) -> App {
        let mut tabs = Vec::new();
        if snapshot.drift.is_some() {
            tabs.push(Tab::Drift);
        }
        if snapshot.changes.is_some() {
            tabs.push(Tab::Changes);
        }
        tabs.extend([Tab::Mappings, Tab::Config]);
        App {
            snapshot,
            tabs,
            tab: 0,
            cursors: [0; 4],
            windows: [Scroll::new(); 4],
            ticked: BTreeSet::new(),
            search: SearchBox::default(),
            mode: Mode::List,
            preview: true,
            notification: None,
            loading: false,
            tick: 0,
            failure: None,
            notified: 0,
            applied: Vec::new(),
            left_alone: Vec::new(),
            landed: true,
            generation: 0,
            diffs: HashMap::new(),
            asked: None,
            after_g: false,
        }
    }

    /// The app before its first read lands: the views say loading, and
    /// `pending` carries only what the configuration says without reading.
    pub fn waiting(pending: Snapshot) -> App {
        let mut app = App::new(pending);
        app.loading = true;
        app.landed = false;
        app
    }

    pub fn current(&self) -> Tab {
        self.tabs[self.tab]
    }

    pub fn notify(&mut self, level: Level, text: impl Into<String>) {
        self.show(Notification::new(level, text));
    }

    pub fn show(&mut self, notification: Notification) {
        self.notification = Some(notification);
        self.notified += 1;
    }

    /// The read that should have replaced the snapshot failed.
    pub fn fail(&mut self, reason: impl Into<String>) {
        self.loading = false;
        self.mode = Mode::List;
        self.failure = Some(PanelFailure {
            headline: "couldn't read the two sides".to_string(),
            reason: reason.into(),
            retry_key: "R",
            cached: false,
        });
    }

    /// A fresh read replaces the old one; the cursor stays where it was and a
    /// tick survives only while its row does.
    pub fn replace(&mut self, snapshot: Snapshot) {
        self.snapshot = snapshot;
        self.loading = false;
        self.landed = true;
        self.failure = None;
        self.generation += 1;
        self.diffs.clear();
        self.asked = None;
        let alive: BTreeSet<String> = self
            .snapshot
            .changes
            .iter()
            .flatten()
            .map(|row| row.change.dest.clone())
            .chain(
                self.snapshot
                    .drift
                    .iter()
                    .flat_map(|drift| drift.rows.iter().map(|row| row.local.clone())),
            )
            .collect();
        self.ticked.retain(|path| alive.contains(path));
        if matches!(self.mode, Mode::Describe { .. }) && matches!(self.selected(), Selected::None) {
            self.mode = Mode::List;
        }
    }

    /// Takes the drift whose rows the mirror's history has classified. The
    /// cursor stays on its file and the ticks stay, though a row that took a
    /// lean moves to that lean's place in the list.
    pub fn settle(&mut self, drift: Drift) {
        let Some(drift_tab) = self.tabs.iter().position(|tab| *tab == Tab::Drift) else {
            self.snapshot.drift = Some(drift);
            return;
        };
        let shown = std::mem::replace(&mut self.tab, drift_tab);
        let on = match self.selected() {
            Selected::Drift(row) => Some((row.mapping, row.rel.clone())),
            _ => None,
        };
        self.snapshot.drift = Some(drift);
        if let Some((mapping, rel)) = on {
            let rows = &self.snapshot.drift.as_ref().expect("just set").rows;
            if let Some(at) = self
                .visible()
                .iter()
                .position(|&at| rows[at].id() == (mapping, rel.as_str()))
            {
                self.cursors[Tab::Drift.slot()] = at;
            }
        }
        self.tab = shown;
    }

    /// Whether rows of the drift on screen still wait on the mirror's
    /// history. Behind a failed read they are not on screen, and the next
    /// read that lands replaces them.
    pub fn settling(&self) -> bool {
        self.failure.is_none()
            && self
                .snapshot
                .drift
                .as_ref()
                .is_some_and(|drift| !drift.unsettled.is_empty())
    }

    pub fn config_lines(&self) -> Vec<ConfigLine> {
        let mut lines = Vec::new();
        for section in &self.snapshot.sections {
            if !lines.is_empty() {
                lines.push(ConfigLine::Gap);
            }
            lines.push(ConfigLine::Heading(section.heading));
            for (key, value) in &section.rows {
                lines.push(ConfigLine::Pair(key.clone(), value.clone()));
            }
        }
        lines
    }

    fn matches(&self, haystacks: &[&str]) -> bool {
        let query = self.search.query.to_lowercase();
        query.is_empty()
            || haystacks
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
    }

    /// How many rows the current view holds before any filter.
    pub fn total(&self) -> usize {
        match self.current() {
            Tab::Drift => self.snapshot.drift.as_ref().map_or(0, |d| d.rows.len()),
            Tab::Changes => self.snapshot.changes.as_ref().map_or(0, Vec::len),
            Tab::Mappings => self.snapshot.mappings.len(),
            Tab::Config => self
                .config_lines()
                .iter()
                .filter(|line| matches!(line, ConfigLine::Pair(..)))
                .count(),
        }
    }

    /// The rows the current view shows under the filter, as positions in its
    /// own list.
    pub fn visible(&self) -> Vec<usize> {
        match self.current() {
            Tab::Drift => self
                .snapshot
                .drift
                .iter()
                .flat_map(|drift| drift.rows.iter().enumerate())
                .filter(|(_, row)| {
                    self.matches(&[
                        &row.display,
                        &row.remote_display,
                        row.lean.word(),
                        row.reason,
                    ])
                })
                .map(|(at, _)| at)
                .collect(),
            Tab::Changes => self
                .snapshot
                .changes
                .iter()
                .flatten()
                .enumerate()
                .filter(|(_, row)| self.matches(&[&row.change.display]))
                .map(|(at, _)| at)
                .collect(),
            Tab::Mappings => self
                .snapshot
                .mappings
                .iter()
                .enumerate()
                .filter(|(_, m)| self.matches(&[&m.src, &m.dest, &m.real_src, &m.real_dest]))
                .map(|(at, _)| at)
                .collect(),
            Tab::Config => {
                let lines = self.config_lines();
                lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| match line {
                        ConfigLine::Gap => self.search.is_empty(),
                        ConfigLine::Heading(_) => true,
                        ConfigLine::Pair(key, value) => self.matches(&[key, value]),
                    })
                    .map(|(at, _)| at)
                    .collect()
            }
        }
    }

    /// How many of the visible rows are records, which is what a count names.
    pub fn visible_count(&self) -> usize {
        match self.current() {
            Tab::Config => {
                let lines = self.config_lines();
                self.visible()
                    .into_iter()
                    .filter(|at| matches!(lines[*at], ConfigLine::Pair(..)))
                    .count()
            }
            _ => self.visible().len(),
        }
    }

    pub fn cursor(&self) -> usize {
        let last = self.visible().len().saturating_sub(1);
        let at = self.cursors[self.current().slot()].min(last);
        self.resting(at, 1).unwrap_or(at)
    }

    /// The nearest row from `at`, looking `step` rows at a time and then the
    /// other way, that the cursor may rest on. In the Config view that is a
    /// setting, never a section's heading or the gap above it.
    fn resting(&self, at: usize, step: isize) -> Option<usize> {
        if self.current() != Tab::Config {
            return Some(at);
        }
        let lines = self.config_lines();
        let visible = self.visible();
        let rests = |at: isize| {
            usize::try_from(at)
                .ok()
                .and_then(|at| visible.get(at))
                .is_some_and(|line| matches!(lines[*line], ConfigLine::Pair(..)))
        };
        [step, -step].into_iter().find_map(|step| {
            let mut probe = at as isize;
            while probe >= 0 && (probe as usize) < visible.len() {
                if rests(probe) {
                    return Some(probe as usize);
                }
                probe += step;
            }
            None
        })
    }

    /// Stands the view's window where a frame with room for `room` of its
    /// rows shows it, and returns the rows to draw. Only the rows and the
    /// cursor feed it, never what the cursor's row holds (ADR 0012).
    pub fn stand(&mut self, room: usize) -> std::ops::Range<usize> {
        let (cursor, rows) = (self.cursor(), self.visible().len());
        self.windows[self.current().slot()].fit(Some(cursor), rows, room)
    }

    /// The view's window as the last frame stood it.
    pub fn window(&self) -> &Scroll {
        &self.windows[self.current().slot()]
    }

    /// The full view's window, while the full view is open.
    pub fn full_window(&mut self) -> Option<&mut Scroll> {
        match &mut self.mode {
            Mode::Describe { scroll } => Some(scroll),
            _ => None,
        }
    }

    /// Moves the cursor `by`: a page is the rows the last frame drew.
    fn step(&mut self, by: Move) {
        let to = self.window().moved(self.cursor(), by, self.visible().len());
        self.move_cursor(to as isize);
    }

    fn move_cursor(&mut self, to: isize) {
        let last = self.visible().len().saturating_sub(1) as isize;
        let from = self.cursor() as isize;
        let at = to.clamp(0, last.max(0)) as usize;
        let step = if to < from { -1 } else { 1 };
        let slot = self.current().slot();
        self.cursors[slot] = self.resting(at, step).unwrap_or(at);
    }

    pub fn selected(&self) -> Selected<'_> {
        let Some(at) = self.visible().get(self.cursor()).copied() else {
            return Selected::None;
        };
        match self.current() {
            Tab::Drift => self
                .snapshot
                .drift
                .as_ref()
                .and_then(|drift| drift.rows.get(at))
                .map_or(Selected::None, Selected::Drift),
            Tab::Changes => self
                .snapshot
                .changes
                .as_ref()
                .and_then(|rows| rows.get(at))
                .map_or(Selected::None, Selected::Change),
            Tab::Mappings => self
                .snapshot
                .mappings
                .get(at)
                .map_or(Selected::None, Selected::Mapping),
            Tab::Config => Selected::None,
        }
    }

    /// The two sides whose difference the selected row shows, the side that
    /// would be overwritten first, and what the difference is called.
    pub fn diff_sides(&self) -> Option<(Option<String>, Option<String>, String)> {
        match self.selected() {
            Selected::Change(row) => {
                let change = &row.change;
                let old = (change.kind != Kind::Added).then(|| change.dest.clone());
                let new = (change.kind != Kind::Removed).then(|| change.src.clone());
                Some((
                    old,
                    new,
                    format!("{} would change", self.snapshot.direction.word()),
                ))
            }
            Selected::Drift(row) => {
                let present = |path: &String, there: bool| there.then(|| path.clone());
                let local = present(&row.local, row.can(Direction::Push));
                let remote = present(&row.remote, row.can(Direction::Pull));
                Some(match row.lean {
                    Lean::Pull => (local, remote, "pull would change".to_string()),
                    _ => (remote, local, "push would change".to_string()),
                })
            }
            _ => None,
        }
    }

    /// The content difference of the selected row, `None` inside while it
    /// has not been read. Drawing never reads it: the loop asks for it
    /// through [`App::wanted_diff`].
    pub fn diff(&self) -> Option<(Option<&FileDiff>, String)> {
        let (old, new, title) = self.diff_sides()?;
        let key = (old.unwrap_or_default(), new.unwrap_or_default());
        Some((self.diffs.get(&key), title))
    }

    /// The content difference the cursor shows and nobody has read yet,
    /// marked as asked for. A difference is read once and kept until the
    /// next snapshot.
    pub fn wanted_diff(&mut self) -> Option<DiffAsk> {
        let shown = self.preview || matches!(self.mode, Mode::Describe { .. });
        if !shown || self.loading || self.failure.is_some() {
            return None;
        }
        let (old, new, _) = self.diff_sides()?;
        let ask = DiffAsk {
            old,
            new,
            generation: self.generation,
        };
        let key = ask.key();
        if self.diffs.contains_key(&key) || self.asked.as_ref() == Some(&key) {
            return None;
        }
        self.asked = Some(key);
        Some(ask)
    }

    /// A content difference has been read; one asked for against an earlier
    /// snapshot is dropped.
    pub fn diff_ready(&mut self, ask: &DiffAsk, diff: FileDiff) {
        if ask.generation != self.generation {
            return;
        }
        let key = ask.key();
        if self.asked.as_ref() == Some(&key) {
            self.asked = None;
        }
        self.diffs.insert(key, diff);
    }

    /// Whether a content difference is on its way.
    pub fn diff_pending(&self) -> bool {
        self.asked.is_some()
    }

    /// Ticks the row under the cursor, or unticks it; false for a row that
    /// cannot be ticked.
    fn toggle_tick(&mut self) -> bool {
        let Some(path) = self.tick_key() else {
            return false;
        };
        if !self.ticked.remove(&path) {
            self.ticked.insert(path);
        }
        true
    }

    /// Whether the row under the cursor is ticked; `None` for a row that
    /// cannot be.
    pub fn cursor_ticked(&self) -> Option<bool> {
        self.tick_key().map(|path| self.ticked.contains(&path))
    }

    fn tick_key(&self) -> Option<String> {
        match self.selected() {
            Selected::Change(row) => Some(row.change.dest.clone()),
            Selected::Drift(row) => Some(row.local.clone()),
            _ => None,
        }
    }

    fn changes_chosen(&self, all: bool) -> Vec<&Row> {
        let rows = self.snapshot.changes.iter().flatten();
        if all {
            return rows.collect();
        }
        let ticked: Vec<&Row> = rows
            .filter(|row| self.ticked.contains(&row.change.dest))
            .collect();
        match (ticked.is_empty(), self.selected()) {
            (true, Selected::Change(row)) => vec![row],
            _ => ticked,
        }
    }

    fn drift_chosen(&self, all: bool) -> Vec<&DriftRow> {
        let rows = self
            .snapshot
            .drift
            .iter()
            .flat_map(|drift| drift.rows.iter());
        if all {
            return rows.collect();
        }
        let ticked: Vec<&DriftRow> = rows
            .filter(|row| self.ticked.contains(&row.local))
            .collect();
        match (ticked.is_empty(), self.selected()) {
            (true, Selected::Drift(row)) => vec![row],
            _ => ticked,
        }
    }

    fn confirm(&mut self, requests: Vec<Request>, left: Vec<(Lean, usize)>) {
        let skipped: usize = left.iter().map(|(_, count)| count).sum();
        let requests: Vec<Request> = requests
            .into_iter()
            .filter(|request| !request.rows.is_empty())
            .collect();
        if requests.is_empty() {
            self.show(if skipped > 0 {
                Notification::refusal("no lean here", "choose p or l")
            } else {
                Notification::new(Level::Info, "nothing to apply here")
            });
            return;
        }
        let mut sentence = requests
            .iter()
            .map(|request| {
                let files = request.rows.len();
                let whither = match request.direction {
                    Direction::Push => "to the mirror",
                    Direction::Pull => "onto this machine",
                };
                format!(
                    "{} {files} file{} {whither}",
                    request.direction.word(),
                    plan::plural(files)
                )
            })
            .collect::<Vec<_>>()
            .join(" and ");
        if skipped > 0 {
            sentence.push_str(&format!(", leaving {skipped} with no direction"));
        }
        self.mode = Mode::Confirm {
            requests,
            sentence,
            left,
        };
    }

    /// The run's rows in the run's direction, or turned around.
    fn apply_changes(&mut self, all: bool, turn_around: bool) {
        let direction = self.snapshot.direction;
        let chosen = self.changes_chosen(all);
        let (rows, direction): (Vec<Row>, Direction) = if turn_around {
            let rows = chosen
                .iter()
                .filter_map(|row| reversed(row, self.snapshot.owner(row)?))
                .collect();
            (rows, direction.reversed())
        } else {
            (chosen.into_iter().cloned().collect(), direction)
        };
        if rows.is_empty() && turn_around {
            self.notify(Level::Warning, "can't keep the destination's version");
            return;
        }
        self.confirm(
            vec![Request {
                direction,
                rows,
                two_way: false,
            }],
            Vec::new(),
        );
    }

    /// Drift rows each in the direction they lean, or all in the one given.
    fn apply_drift(&mut self, all: bool, forced: Option<Direction>) {
        let chosen = self.drift_chosen(all);
        let mut left: Vec<(Lean, usize)> = Vec::new();
        let mut requests: Vec<Request> = [Direction::Push, Direction::Pull]
            .into_iter()
            .map(|direction| Request {
                direction,
                rows: Vec::new(),
                two_way: true,
            })
            .collect();
        for row in chosen {
            let direction = match (forced, row.lean) {
                (Some(direction), _) => Some(direction),
                (None, Lean::Push) => Some(Direction::Push),
                (None, Lean::Pull) => Some(Direction::Pull),
                (None, _) => None,
            };
            match direction.and_then(|direction| Some((direction, directed(row, direction)?))) {
                Some((Direction::Push, change)) => requests[0].rows.push(change),
                Some((Direction::Pull, change)) => requests[1].rows.push(change),
                None => match left.iter_mut().find(|(lean, _)| *lean == row.lean) {
                    Some((_, count)) => *count += 1,
                    None => left.push((row.lean, 1)),
                },
            }
        }
        self.confirm(requests, left);
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Option<Effect> {
        let after_g = std::mem::take(&mut self.after_g);
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(Effect::Quit);
        }
        // The rows on screen are the last read's, about to be replaced: no key
        // may act on them.
        if self.loading {
            if key.code == KeyCode::Char('q') {
                return Some(Effect::Quit);
            }
            if matches!(self.mode, Mode::Keys | Mode::Done(_)) {
                self.mode = Mode::List;
            }
            return None;
        }

        if let Mode::Confirm { requests, left, .. } = &self.mode {
            let effect = (key.code == KeyCode::Char('y')).then(|| Effect::Apply(requests.clone()));
            self.left_alone = if effect.is_some() {
                left.clone()
            } else {
                Vec::new()
            };
            if effect.is_none() {
                self.notify(Level::Info, "nothing was written");
            }
            self.mode = Mode::List;
            return effect;
        }
        // A ctrl chord is its own key, never the letter it is held with
        // (ADR 0020).
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.search.active {
            match key.code {
                KeyCode::Esc => self.search.cancel(),
                KeyCode::Enter => self.search.apply(),
                KeyCode::Backspace => self.search.backspace(),
                KeyCode::Char(c) if !ctrl => self.search.input(c),
                _ => {}
            }
            self.move_cursor(0);
            return None;
        }
        if matches!(self.mode, Mode::Keys | Mode::Done(_)) {
            self.mode = Mode::List;
            return None;
        }
        // `g` prefixes a key: `g g` the top, `g t` and `g T` the next and the
        // previous view, wrapping, from the list and out of the full view.
        // Any other key after it does nothing.
        if after_g {
            match (key.code, &self.mode) {
                _ if ctrl => {}
                (KeyCode::Char('g'), Mode::List) => self.step(Move::First),
                (KeyCode::Char('g'), _) => self.pan(Move::First),
                (KeyCode::Char(step @ ('t' | 'T')), _) => {
                    self.mode = Mode::List;
                    let views = self.tabs.len();
                    let by = if step == 't' { 1 } else { views - 1 };
                    self.tab = (self.tab + by) % views;
                }
                _ => {}
            }
            return None;
        }
        if key.code == KeyCode::Char('g') && !ctrl {
            self.after_g = true;
            return None;
        }
        let motion = motion(key);
        if matches!(self.mode, Mode::Describe { .. }) {
            if let Some(by) = motion {
                self.pan(by);
                return None;
            }
            if ctrl {
                return None;
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('h') | KeyCode::Char('q') | KeyCode::Enter => {
                    self.mode = Mode::List;
                }
                KeyCode::Char(' ') => {
                    if self.toggle_tick() {
                        self.move_cursor(self.cursor() as isize + 1);
                        self.pan(Move::First);
                    }
                }
                KeyCode::Char('J') => {
                    self.move_cursor(self.cursor() as isize + 1);
                    self.pan(Move::First);
                }
                KeyCode::Char('K') => {
                    self.move_cursor(self.cursor() as isize - 1);
                    self.pan(Move::First);
                }
                KeyCode::Char('?') => self.mode = Mode::Keys,
                _ => {}
            }
            return None;
        }

        if let Some(by) = motion {
            self.step(by);
            return None;
        }
        if ctrl {
            return None;
        }
        let cursor = self.cursor() as isize;
        match key.code {
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Esc => {
                if self.notification.take().is_none() && !self.search.is_empty() {
                    self.search.cancel();
                }
            }
            KeyCode::Char('/') => self.search.open(),
            // With a query kept every visible row is a match, so the next
            // match is the next row, wrapping.
            KeyCode::Char(step @ ('n' | 'N')) if !self.search.is_empty() => {
                let rows = self.visible().len() as isize;
                if rows > 0 {
                    let by = if step == 'n' { 1 } else { rows - 1 };
                    self.move_cursor((cursor + by) % rows);
                }
            }
            KeyCode::Char('?') => self.mode = Mode::Keys,
            KeyCode::Char('d') => self.preview = !self.preview,
            KeyCode::Char('R') => return Some(Effect::Refresh { fetch: false }),
            KeyCode::Char('f') => return Some(Effect::Refresh { fetch: true }),
            KeyCode::Enter => {
                if !matches!(self.selected(), Selected::None) {
                    self.mode = Mode::Describe {
                        scroll: Scroll::new(),
                    };
                }
            }
            KeyCode::Char(' ') => {
                if self.toggle_tick() {
                    self.move_cursor(cursor + 1);
                }
            }
            KeyCode::Char(action @ ('a' | 'A' | 'r' | 'p' | 'l')) => match (self.current(), action)
            {
                (Tab::Changes, 'a') => self.apply_changes(false, false),
                (Tab::Changes, 'A') => self.apply_changes(true, false),
                (Tab::Changes, 'r') => self.apply_changes(false, true),
                (Tab::Drift, 'a') => self.apply_drift(false, None),
                (Tab::Drift, 'A') => self.apply_drift(true, None),
                (Tab::Drift, 'p') => self.apply_drift(false, Some(Direction::Push)),
                (Tab::Drift, 'l') => self.apply_drift(false, Some(Direction::Pull)),
                _ => {}
            },
            _ => {}
        }
        None
    }

    /// Moves the full view's window `by`. Its lines are counted by the frame
    /// that draws them, so before the first one the move is unbounded and the
    /// frame holds it inside what it shows.
    fn pan(&mut self, by: Move) {
        if let Mode::Describe { scroll } = &mut self.mode {
            let (above, below) = scroll.hidden();
            let lines = match scroll.visible() {
                0 => usize::MAX,
                drawn => above + below + drawn,
            };
            scroll.pan(by, lines);
        }
    }

    /// The keys the footer names for what is on screen, the key list first.
    /// The lowest rank leaves a narrow footer first; the key list, and the way
    /// out of what waits for an answer, never do (ADR 0018).
    pub fn hints(&self) -> Vec<Hint<'static>> {
        const fn hint(key: &'static str, label: &'static str, rank: u8) -> Hint<'static> {
            Hint::ranked(key, label, label, rank)
        }
        const HELP: Hint = Hint::fixed("?", "help");
        const QUIT: Hint = hint("q", "quit", 1);
        const MOVE: Hint = hint("j/k", "move", 2);
        const OPEN: Hint = hint("enter", "open", 3);
        const FILTER: Hint = hint("/", "filter", 4);
        const TICK: Hint = hint("space", "tick", 6);
        const GO_TO: Hint = hint("g", "go to", 8);
        if self.loading {
            return vec![Hint::fixed("q", "quit")];
        }
        if self.failure.is_some() {
            return vec![Hint::fixed("R", "retry"), Hint::fixed("q", "quit")];
        }
        if self.search.active {
            return vec![Hint::fixed("enter", "keep"), Hint::fixed("esc", "clear")];
        }
        let full = matches!(self.mode, Mode::Describe { .. });
        if self.going_to() {
            return vec![
                hint("t", "next view", 3),
                hint("T", "previous view", 2),
                hint("g", if full { "top" } else { "first row" }, 1),
                Hint::fixed("esc", "cancel"),
            ];
        }
        match (&self.mode, self.current()) {
            (Mode::Confirm { .. }, _) => vec![
                Hint::fixed("y", "apply"),
                Hint::fixed("any other key", "cancel"),
            ],
            (Mode::Keys, _) => vec![Hint::fixed("any key", "close")],
            (Mode::Done(_), _) => vec![Hint::fixed("any key", "back to the list")],
            (Mode::Describe { .. }, tab) => {
                let mut hints = vec![HELP, hint("j/k", "scroll", 2)];
                if matches!(tab, Tab::Changes | Tab::Drift) {
                    hints.extend([TICK, hint("J/K", "file", 4)]);
                } else {
                    hints.push(hint("J/K", "next", 4));
                }
                hints.extend([hint("g", "go to", 3), hint("esc", "back", 7)]);
                hints
            }
            (Mode::List, Tab::Changes) => vec![
                HELP,
                MOVE,
                OPEN,
                TICK,
                hint("a", "apply", 9),
                GO_TO,
                FILTER,
                QUIT,
            ],
            (Mode::List, Tab::Drift) => vec![
                HELP,
                MOVE,
                OPEN,
                TICK,
                hint("a", "apply", 9),
                hint("p/l", "send", 5),
                GO_TO,
                FILTER,
                QUIT,
            ],
            (Mode::List, Tab::Mappings) => {
                vec![
                    HELP,
                    MOVE,
                    OPEN,
                    hint("d", "detail", 5),
                    GO_TO,
                    FILTER,
                    QUIT,
                ]
            }
            (Mode::List, Tab::Config) => vec![HELP, MOVE, GO_TO, FILTER, QUIT],
        }
    }

    /// Whether a `g` waits for the key it prefixes, which the footer leads with.
    pub fn going_to(&self) -> bool {
        self.after_g && !self.loading && self.failure.is_none()
    }

    /// The line left in the scrollback when the cockpit closes.
    pub fn exit_line(&self) -> String {
        if !self.landed {
            return format!("{}: left before the read finished", self.snapshot.command);
        }
        let mut line = self.snapshot.summary();
        for applied in &self.applied {
            line.push_str(&format!(" · {applied}"));
        }
        line
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cockpit::Session;
    use crate::config::Config;
    use crate::paths::{self, Env};
    use crate::plan::Filter;
    use crate::run::Options;
    use crate::state::SyncState;
    use crate::ui::Palette;
    use cli_ui::Tail;
    use std::fs;

    pub(crate) struct World {
        _dir: tempfile::TempDir,
        pub root: String,
    }

    impl World {
        pub fn new() -> World {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path())
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            for folder in ["local", "mirror", "home"] {
                fs::create_dir_all(format!("{root}/{folder}")).unwrap();
            }
            World { _dir: dir, root }
        }
        pub fn at(&self, rel: &str) -> String {
            format!("{}/{rel}", self.root)
        }
        pub fn write(&self, rel: &str, content: &str) {
            fs::create_dir_all(paths::dir_name(&self.at(rel))).unwrap();
            fs::write(self.at(rel), content).unwrap();
        }
        pub fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.at(rel)).unwrap()
        }
        pub fn session(&self, command: &str) -> Session {
            self.configured(command, "")
        }
        /// A session over the one mapping, with `rest` added to its table.
        pub fn configured(&self, command: &str, rest: &str) -> Session {
            self.write(
                "dotsync.toml",
                &format!(
                    "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n{rest}"
                ),
            );
            let env = Env::fixed([
                ("HOME", self.at("home")),
                ("ROOT", self.root.clone()),
                ("XDG_DATA_HOME", self.at("data")),
                ("XDG_STATE_HOME", self.at("state")),
            ]);
            let direction = match command {
                "pull" => Direction::Pull,
                _ => Direction::Push,
            };
            let config = Config::load(&self.at("dotsync.toml"), direction, &env).unwrap();
            Session {
                config,
                command: command.to_string(),
                direction,
                options: Options::default(),
                filter: Filter::default(),
                palette: Palette::plain(),
            }
        }
        pub fn app(&self, command: &str) -> (Session, App) {
            let session = self.session(command);
            let app = App::new(session.snapshot(false).unwrap());
            (session, app)
        }
    }

    pub(crate) fn press(app: &mut App, keys: &str) -> Option<Effect> {
        let mut last = None;
        for c in keys.chars() {
            let code = match c {
                '\n' => KeyCode::Enter,
                '\t' => KeyCode::Tab,
                '\x1b' => KeyCode::Esc,
                c => KeyCode::Char(c),
            };
            last = app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        last
    }

    /// A key held with ctrl, or one that is no character.
    pub(crate) fn chord(app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> Option<Effect> {
        app.on_key(KeyEvent::new(code, modifiers))
    }

    /// Reads the content difference the cursor wants, as the terminal loop's
    /// reader does, before a test looks at the screen.
    pub(crate) fn settle(app: &mut App) {
        if let Some(ask) = app.wanted_diff() {
            let diff = ask.read();
            app.diff_ready(&ask, diff);
        }
    }

    /// Carries out an effect the way the terminal loop does.
    pub(crate) fn carry_out(session: &Session, app: &mut App, effect: Option<Effect>) {
        if let Some(Effect::Apply(requests)) = effect {
            for request in &requests {
                let report = session.apply(&app.snapshot, request);
                app.applied.push(report.summary(request.direction));
            }
            app.replace(session.snapshot(false).unwrap());
        }
    }

    #[test]
    fn every_command_has_the_same_three_views_and_opens_on_its_differences() {
        let world = World::new();
        let (_, status) = world.app("status");
        let (_, push) = world.app("push");
        assert_eq!(status.tabs, [Tab::Drift, Tab::Mappings, Tab::Config]);
        assert_eq!(push.tabs, [Tab::Changes, Tab::Mappings, Tab::Config]);
        for app in [&status, &push] {
            let words: Vec<&str> = app.tabs.iter().map(|tab| tab.word()).collect();
            assert_eq!(words, ["differences", "mappings", "config"]);
            assert_eq!(app.tab, 0);
        }
    }

    #[test]
    fn nothing_is_written_until_y_confirms_the_stated_number() {
        let world = World::new();
        world.write("local/a", "a");
        world.write("local/b", "b");
        let (session, mut app) = world.app("push");

        assert_eq!(press(&mut app, "A"), None);
        let Mode::Confirm { sentence, .. } = &app.mode else {
            panic!("an apply waits for a confirmation");
        };
        assert_eq!(sentence, "push 2 files to the mirror");

        let declined = press(&mut app, "n");
        assert_eq!(declined, None);
        assert!(!fs::exists(world.at("mirror/a")).unwrap());

        press(&mut app, "A");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);
        assert_eq!(world.read("mirror/b"), "b");
        assert_eq!(app.snapshot.changes.as_ref().map(Vec::len), Some(0));
    }

    #[test]
    fn a_applies_the_row_under_the_cursor_and_ticked_rows_when_any_are_ticked() {
        let world = World::new();
        for name in ["a", "b", "c"] {
            world.write(&format!("local/{name}"), name);
        }
        let (session, mut app) = world.app("push");

        press(&mut app, "ja");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);
        assert!(fs::exists(world.at("mirror/b")).unwrap());
        assert!(!fs::exists(world.at("mirror/a")).unwrap());

        press(&mut app, "gg  a");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);
        assert!(fs::exists(world.at("mirror/a")).unwrap());
        assert!(fs::exists(world.at("mirror/c")).unwrap());
        assert!(app.ticked.is_empty());
    }

    #[test]
    fn r_takes_the_destinations_version_of_a_modified_file() {
        let world = World::new();
        world.write("local/f", "mine");
        world.write("mirror/f", "theirs");
        let (session, mut app) = world.app("push");

        press(&mut app, "r");
        let Mode::Confirm { sentence, .. } = &app.mode else {
            panic!("a reverse waits for a confirmation");
        };
        assert_eq!(sentence, "pull 1 file onto this machine");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);

        assert_eq!(world.read("local/f"), "theirs");
    }

    #[test]
    fn in_the_config_view_the_cursor_rests_on_settings_and_steps_over_headings() {
        let world = World::new();
        world.write("local/f", "x");
        let (_, mut app) = world.app("push");
        press(&mut app, "gtgt");
        assert_eq!(app.current(), Tab::Config);
        let lines = app.config_lines();
        let rests_on_a_setting =
            |app: &App| matches!(lines[app.visible()[app.cursor()]], ConfigLine::Pair(..));
        assert!(rests_on_a_setting(&app), "the first row is a heading");
        for _ in 0..lines.len() {
            press(&mut app, "j");
            assert!(rests_on_a_setting(&app));
        }
        for _ in 0..lines.len() {
            press(&mut app, "k");
            assert!(rests_on_a_setting(&app));
        }
        assert!(lines.contains(&ConfigLine::Gap), "sections are set apart");
    }

    #[test]
    fn r_on_a_file_only_the_source_has_is_refused_in_words() {
        let world = World::new();
        world.write("local/new", "x");
        let (_, mut app) = world.app("push");
        assert_eq!(press(&mut app, "r"), None);
        assert_eq!(app.mode, Mode::List);
        assert!(
            app.notification
                .as_ref()
                .is_some_and(|n| n.text == "can't keep the destination's version")
        );
    }

    #[test]
    fn drift_rows_travel_the_way_they_lean_and_a_row_with_no_lean_waits_for_a_direction() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "y");
        world.write("local/both", "one");
        world.write("mirror/both", "two");
        let (session, mut app) = world.app("status");

        press(&mut app, "A");
        let Mode::Confirm { sentence, .. } = &app.mode else {
            panic!("a sync waits for a confirmation");
        };
        assert_eq!(
            sentence,
            "push 1 file to the mirror and pull 1 file onto this machine, leaving 1 with no direction"
        );
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);

        assert_eq!(world.read("mirror/mine"), "x");
        assert_eq!(world.read("local/theirs"), "y");
        assert_eq!(world.read("local/both"), "one");

        press(&mut app, "l");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);
        assert_eq!(world.read("local/both"), "two");
        assert!(app.snapshot.drift.as_ref().unwrap().aligned());
    }

    #[test]
    fn a_synced_file_edited_on_one_side_leans_away_from_it_on_the_next_read() {
        let world = World::new();
        world.write("local/f", "v1");
        let (session, mut app) = world.app("status");
        press(&mut app, "a");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);

        world.write("mirror/f", "v2 from the other machine");
        app.replace(session.snapshot(false).unwrap());

        let row = &app.snapshot.drift.as_ref().unwrap().rows[0];
        assert_eq!(row.lean, Lean::Pull);
        assert!(
            SyncState::load(&session.config.state_path())
                .base(&world.at("local/f"))
                .is_some()
        );
    }

    #[test]
    fn the_filter_narrows_the_view_and_esc_clears_it() {
        let world = World::new();
        world.write("local/nvim/init.lua", "x");
        world.write("local/zsh/zshrc", "x");
        let (_, mut app) = world.app("push");
        let all = app.visible().len();

        press(&mut app, "/zsh\n");
        assert_eq!(app.visible().len(), 2);
        assert_eq!(app.total(), all);
        assert!(!app.search.active);

        press(&mut app, "\x1b");
        assert_eq!(app.visible().len(), all);
    }

    #[test]
    fn enter_describes_the_row_with_its_content_difference_and_esc_returns() {
        let world = World::new();
        world.write("local/f", "one\ntwo\n");
        world.write("mirror/f", "one\n2\n");
        let (_, mut app) = world.app("push");

        press(&mut app, "\n");
        assert_eq!(
            app.mode,
            Mode::Describe {
                scroll: Scroll::new()
            }
        );
        settle(&mut app);
        let (diff, title) = app.diff().unwrap();
        let diff = diff.unwrap();
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert_eq!(title, "push would change");

        press(&mut app, "\x1b");
        assert_eq!(app.mode, Mode::List);
    }

    #[test]
    fn a_drift_settled_by_the_mirrors_history_keeps_the_cursor_on_its_file_and_the_ticks() {
        let world = World::new();
        for name in ["a", "b", "c"] {
            world.write(&format!("local/{name}"), name);
        }
        let (_, mut app) = world.app("status");
        assert_eq!(app.current(), Tab::Drift);
        press(&mut app, " ");
        assert_eq!(app.cursor(), 1);

        let mut settled = app.snapshot.drift.clone().unwrap();
        settled.rows.rotate_left(1);
        app.settle(settled);

        let Selected::Drift(row) = app.selected() else {
            panic!("a drift row is selected");
        };
        assert!(row.local.ends_with("/b"), "{}", row.local);
        assert_eq!(app.cursor(), 0);
        assert!(app.ticked.iter().any(|path| path.ends_with("/a")));
    }

    #[test]
    fn rows_waiting_on_the_history_stop_keeping_the_loop_busy_once_a_read_fails() {
        let world = World::new();
        world.write("local/a", "a");
        let (_, mut app) = world.app("status");
        let drift = app.snapshot.drift.as_mut().unwrap();
        drift.unsettled = vec![(world.at("mirror"), vec![(0, "a".to_string())])];
        assert!(app.settling());
        app.fail("mirror: Permission denied");
        assert!(
            !app.settling(),
            "the failure, not the waiting rows, is on screen"
        );
    }

    #[test]
    fn space_in_the_full_view_ticks_the_file_and_opens_the_next_one() {
        let world = World::new();
        for name in ["a", "b", "c"] {
            world.write(&format!("local/{name}"), name);
        }
        let (_, mut app) = world.app("push");
        press(&mut app, "\n ");
        assert_eq!(
            app.mode,
            Mode::Describe {
                scroll: Scroll::new()
            }
        );
        assert_eq!(app.cursor(), 1);
        assert_eq!(app.ticked.len(), 1);
        press(&mut app, "K ");
        assert!(
            app.ticked.is_empty(),
            "space ticks and unticks, as in the list"
        );
    }

    #[test]
    fn space_in_the_full_view_of_a_row_that_cannot_be_ticked_does_nothing() {
        let world = World::new();
        world.write("local/a", "a");
        let (_, mut app) = world.app("push");
        press(&mut app, "gt\n ");
        assert_eq!(app.current(), Tab::Mappings);
        assert_eq!(
            app.mode,
            Mode::Describe {
                scroll: Scroll::new()
            }
        );
        assert!(app.ticked.is_empty());
    }

    #[test]
    fn the_full_views_footer_names_tick_and_the_next_file() {
        let world = World::new();
        world.write("local/a", "a");
        let (_, mut app) = world.app("push");
        press(&mut app, "\n");
        let named = |app: &App| -> Vec<(&str, &str)> {
            app.hints()
                .iter()
                .map(|hint| (hint.key, hint.label))
                .collect()
        };
        assert_eq!(
            named(&app),
            [
                ("?", "help"),
                ("j/k", "scroll"),
                ("space", "tick"),
                ("J/K", "file"),
                ("g", "go to"),
                ("esc", "back")
            ]
        );
        press(&mut app, "\x1bgt\n");
        assert_eq!(app.current(), Tab::Mappings);
        assert_eq!(
            named(&app),
            [
                ("?", "help"),
                ("j/k", "scroll"),
                ("J/K", "next"),
                ("g", "go to"),
                ("esc", "back")
            ]
        );
    }

    #[test]
    fn a_content_difference_is_asked_for_once_and_kept_until_the_next_snapshot() {
        let world = World::new();
        world.write("local/f", "one\n");
        world.write("mirror/f", "two\n");
        let (session, mut app) = world.app("push");

        let ask = app
            .wanted_diff()
            .expect("the cursor's row wants its difference");
        assert_eq!(app.wanted_diff(), None, "asked once while it is on its way");
        assert!(app.diff().unwrap().0.is_none());

        app.diff_ready(&ask, ask.read());
        assert_eq!(app.diff().unwrap().0.unwrap().added, 1);
        assert_eq!(app.wanted_diff(), None, "kept, never read again");

        app.replace(session.snapshot(false).unwrap());
        assert!(app.wanted_diff().is_some(), "a new snapshot reads it again");
    }

    #[test]
    fn a_content_difference_that_arrives_for_a_replaced_snapshot_is_dropped() {
        let world = World::new();
        world.write("local/f", "one\n");
        world.write("mirror/f", "two\n");
        let (session, mut app) = world.app("push");
        let stale = app.wanted_diff().unwrap();
        let read_before = stale.read();

        world.write("mirror/f", "one\nthree\n");
        app.replace(session.snapshot(false).unwrap());
        app.diff_ready(&stale, read_before);

        assert!(app.diff().unwrap().0.is_none());
        settle(&mut app);
        assert_eq!(app.diff().unwrap().0.unwrap().removed, 1);
    }

    #[test]
    fn no_key_acts_on_the_rows_of_a_read_about_to_be_replaced() {
        let world = World::new();
        world.write("local/a", "a");
        let (_, mut app) = world.app("push");
        app.loading = true;

        assert_eq!(press(&mut app, "ay"), None);
        assert_eq!(press(&mut app, " "), None);
        assert!(app.ticked.is_empty());
        assert_eq!(press(&mut app, "q"), Some(Effect::Quit));
    }

    #[test]
    fn leaving_before_the_first_read_lands_says_so_and_claims_no_result() {
        let world = World::new();
        let session = world.session("status");
        let app = App::waiting(session.pending());
        assert!(app.loading);
        assert_eq!(app.exit_line(), "status: left before the read finished");
    }

    #[test]
    fn q_quits_and_the_line_left_behind_says_what_was_seen_and_applied() {
        let world = World::new();
        world.write("local/a", "a");
        let (session, mut app) = world.app("push");
        press(&mut app, "a");
        let effect = press(&mut app, "y");
        carry_out(&session, &mut app, effect);

        assert_eq!(press(&mut app, "q"), Some(Effect::Quit));
        assert_eq!(
            app.exit_line(),
            "push: 1 mapping, 1 valid · no differences · pushed 1 file"
        );
    }

    #[test]
    fn the_footer_names_only_keys_that_act_in_the_view_and_begins_with_the_key_list() {
        let world = World::new();
        let (_, mut app) = world.app("push");
        assert_eq!(app.hints().first(), Some(&Hint::fixed("?", "help")));
        press(&mut app, "gt");
        assert!(!app.hints().iter().any(|hint| hint.label == "apply"));
    }

    #[test]
    fn a_refusal_fits_the_floor_so_no_screen_ever_cuts_it() {
        let world = World::new();
        world.write("local/new", "x");
        world.write("local/both", "1");
        world.write("mirror/both", "2");
        let (_, mut push) = world.app("push");
        press(&mut push, "r");
        let (_, mut status) = world.app("status");
        press(&mut status, "a");
        press(&mut status, "\x1b");
        press(&mut push, "Gan");
        let leanless = World::new();
        leanless.write("local/both", "1");
        leanless.write("mirror/both", "2");
        let (_, mut no_lean) = leanless.app("status");
        press(&mut no_lean, "a");
        assert_eq!(
            no_lean
                .notification
                .as_ref()
                .and_then(|said| said.tail.clone()),
            Some(Tail::NextStep("choose p or l".to_string()))
        );
        for app in [&push, &status, &no_lean] {
            let said = app.notification.as_ref().expect("a refusal is said");
            let whole = match &said.tail {
                Some(Tail::Cause(tail) | Tail::NextStep(tail)) => format!("{} - {tail}", said.text),
                None => said.text.clone(),
            };
            assert!(whole.chars().count() <= 36, "{whole}");
        }
    }

    #[test]
    fn a_ctrl_chord_never_acts_as_the_letter_it_is_held_with() {
        let world = World::new();
        for at in 0..30 {
            world.write(&format!("local/file{at:02}"), "x");
        }
        let (_, mut app) = world.app("push");
        let ctrl = |app: &mut App, c: char| chord(app, KeyCode::Char(c), KeyModifiers::CONTROL);

        // ctrl+d and ctrl+f move; the detail panel stays and nothing is fetched.
        assert_eq!(ctrl(&mut app, 'd'), None);
        assert!(app.preview);
        assert_eq!(ctrl(&mut app, 'f'), None);
        assert!(app.cursor() > 0);
        // A chord with no meaning of its own does nothing: no quit, no
        // re-read, no tick, no apply waiting for its answer, no pending `g`.
        for c in ['q', 'R', 'a', ' ', 'g', '?', '/'] {
            assert_eq!(ctrl(&mut app, c), None, "ctrl+{c}");
        }
        assert_eq!(app.mode, Mode::List);
        assert!(app.ticked.is_empty());
        assert!(!app.going_to());
        assert!(!app.search.active);

        // The plain letters keep their meanings.
        press(&mut app, "d");
        assert!(!app.preview);
        assert_eq!(press(&mut app, "f"), Some(Effect::Refresh { fetch: true }));

        // In the filter a chord types nothing.
        press(&mut app, "/");
        ctrl(&mut app, 'd');
        assert!(app.search.query.is_empty());
    }

    #[test]
    fn before_any_frame_a_page_is_one_row_and_the_ends_are_the_ends() {
        let world = World::new();
        for at in 0..30 {
            world.write(&format!("local/file{at:02}"), "x");
        }
        let (_, mut app) = world.app("push");

        chord(&mut app, KeyCode::PageDown, KeyModifiers::NONE);
        assert_eq!(app.cursor(), 1);
        chord(&mut app, KeyCode::End, KeyModifiers::NONE);
        assert_eq!(app.cursor(), 29);
        chord(&mut app, KeyCode::PageUp, KeyModifiers::NONE);
        assert_eq!(app.cursor(), 28);
        chord(&mut app, KeyCode::Home, KeyModifiers::NONE);
        assert_eq!(app.cursor(), 0);
    }

    #[test]
    fn n_and_capital_n_step_through_the_rows_a_kept_filter_matched() {
        let world = World::new();
        for name in ["zsh-a", "zsh-b", "other"] {
            world.write(&format!("local/{name}"), "x");
        }
        let (_, mut app) = world.app("push");
        press(&mut app, "/zsh\n");
        assert_eq!(app.cursor(), 0);
        press(&mut app, "n");
        assert_eq!(app.cursor(), 1);
        press(&mut app, "n");
        assert_eq!(app.cursor(), 0);
        press(&mut app, "N");
        assert_eq!(app.cursor(), 1);
    }
}
