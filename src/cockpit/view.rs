//! How the cockpit is drawn: a pure function of the app's state and the
//! terminal's size, recomputed each frame. Every colour comes from the
//! palette and every shared shape from `cli_ui`; the layout is the design
//! system's, one header row, the views as a tab row, a body of bordered
//! panels and one footer row (ADR 0018).

use cli_ui::blocking::render_blocking;
use cli_ui::panel::render_panel_state;
use cli_ui::search::{highlight, title_with_query};
use cli_ui::{
    Blocking, Chrome, Focus, Hint, Lead, PanelState, Recovery, Styles, View, bordered, caveat,
    footer, render_chrome, truncate, view_tabs,
};
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Clear, HighlightSpacing, List, ListItem, ListState, Padding, Paragraph,
};

use crate::config::Direction;
use crate::drift::{DriftRow, Lean};
use crate::engine::Kind;
use crate::error::{ConfigError, ConfigErrorKind};
use crate::plan::Row;
use crate::ui::components::{
    Flags, change_count, change_mark, diff_line, flag_gutter, lean_word, path_cell, tick,
    truncate_middle, width,
};
use crate::ui::{MIN_WIDTH, Palette, tokens};

use super::app::{App, Applied, ConfigLine, Mode, Selected, Tab};
use super::{MappingView, Request};

/// The columns the list must leave spare for the detail to sit beside it.
const PANE_BESIDE_SPARE: usize = 44;
/// The body height under which the detail panel is not drawn.
const PANE_FROM_ROWS: u16 = 10;
/// The body height under which caveats and the column header give way.
const TALL_FROM_ROWS: u16 = 8;
/// The cells the label column of a row's detail takes.
const LABEL: usize = 9;

/// The one container: the shared bordered region with the one cell of
/// horizontal inset every panel keeps, so its inner width is its own less 4.
pub(super) fn panel(title: impl Into<String>, focus: Focus, palette: &Palette) -> Block<'static> {
    bordered(title, focus, palette).padding(Padding::horizontal(1))
}

pub fn render(frame: &mut Frame, app: &mut App, palette: &Palette) {
    let area = frame.area();
    let cols = area.width as usize;
    let described = selected_name(app);
    let spelled = header_counts(app, palette);
    let marks = header_marks(app, palette);
    let title = title(app, described.as_deref(), &marks, cols);
    let lead = "dotsync".len() + 5 + width(&title) + 4;
    let spelled_width: usize = spelled.iter().map(Span::width).sum::<usize>() + 1;
    let trailing = if lead + spelled_width <= cols {
        spelled
    } else {
        marks
    };
    let body = render_chrome(
        frame,
        area,
        Chrome {
            brand: "dotsync",
            title: &title,
            context: Some(&app.snapshot.config_path),
            trailing: Some(trailing),
            views: Some(view_row(app, cols, palette)),
            notification: app.notification.as_ref(),
            hints: footer_row(app, cols, palette),
        },
        palette,
    );
    if body.height == 0 || body.width == 0 {
        return;
    }

    if let Mode::Done(applied) = &app.mode {
        render_done(frame, body, applied, palette);
        return;
    }
    if matches!(app.mode, Mode::Describe { .. }) {
        let lines = detail(app, palette, body.width.saturating_sub(4) as usize, true);
        render_describe(frame, body, app, lines, palette);
        return;
    }
    let tall = body.height >= TALL_FROM_ROWS;
    let pane = app.preview
        && described.is_some()
        && !app.loading
        && app.failure.is_none()
        && body.height >= PANE_FROM_ROWS;
    let cols = body.width as usize;
    let spare = cols.saturating_sub(natural_width(app, palette));
    let beside = spare >= PANE_BESIDE_SPARE;
    let cap = if beside {
        (cols * 2 / 5).min(spare - 1)
    } else {
        cols
    };
    let lines = if pane {
        detail(app, palette, cap.saturating_sub(4), false)
    } else {
        Vec::new()
    };
    let pane_width = if beside { cap as u16 } else { body.width };
    let fixed = 2
        + shown_caveats(app, tall).len() as u16
        + u16::from(tall && app.current() == Tab::Mappings);
    let (list_area, pane_area) = split(
        body,
        pane.then_some(if beside { Pane::Beside } else { Pane::Below }),
        pane_width,
        (app.visible().len() as u16, fixed),
        lines.len() as u16 + 2,
    );
    render_list(frame, list_area, app, tall, palette);
    if let Some(mut pane_area) = pane_area {
        let shown = fit_hunks(lines, pane_area.height.saturating_sub(2) as usize, palette);
        pane_area.height = pane_area.height.min(shown.len() as u16 + 2);
        let block = panel("detail", Focus::Idle, palette);
        let inner = block.inner(pane_area);
        frame.render_widget(block, pane_area);
        draw_title_meta(frame, pane_area, "detail", "d closes", palette.muted());
        frame.render_widget(Paragraph::new(shown), inner);
    }
    match &app.mode {
        Mode::Keys => render_keys(frame, body, app, palette),
        Mode::Confirm { requests, left, .. } => {
            render_confirm(frame, body, requests, left, palette);
        }
        _ => {}
    }
}

/// The command, then the path the full view opened. Where the row cannot hold
/// both beside the counts a step leaves whole, the command before the path;
/// a path too long to stand alone leaves too, since the panel below names it.
fn title(app: &App, described: Option<&str>, counts: &[Span], cols: usize) -> String {
    let command = app.snapshot.command.clone();
    let (Mode::Describe { .. }, Some(path)) = (&app.mode, described) else {
        return command;
    };
    let counts: usize = counts.iter().map(Span::width).sum::<usize>() + 1;
    [format!("{command}  ›  {path}"), path.to_string()]
        .into_iter()
        .find(|title| "dotsync  ›  ".chars().count() + width(title) + counts <= cols)
        .unwrap_or(command)
}

/// The views as the shared tab row, each with how many rows it lists. A read
/// in flight and a read that failed have counted nothing.
fn view_row(app: &App, cols: usize, palette: &Palette) -> Line<'static> {
    let counted = !app.loading && app.failure.is_none();
    let counts: Vec<Option<String>> = app
        .tabs
        .iter()
        .map(|tab| {
            match tab {
                Tab::Drift => app.snapshot.drift.as_ref().map(|drift| drift.rows.len()),
                Tab::Changes => app.snapshot.changes.as_ref().map(Vec::len),
                Tab::Mappings => Some(app.snapshot.mappings.len()),
                Tab::Config => None,
            }
            .filter(|_| counted)
            .map(|count| count.to_string())
        })
        .collect();
    let views: Vec<View> = app
        .tabs
        .iter()
        .zip(&counts)
        .map(|(tab, count)| match count {
            Some(count) => View::counted(tab.word(), count),
            None => View::new(tab.word()),
        })
        .collect();
    view_tabs(&views, app.tab, Some(cols), palette)
}

/// The footer: the keys that act now. While a `g` waits for its second key it
/// leads as the selected ribbon with what the prefix does, and the keys that
/// complete it follow. They leave whole, lowest rank first, before the word
/// does; the way out never leaves.
fn footer_row(app: &App, cols: usize, palette: &Palette) -> Line<'static> {
    let lead = if app.going_to() {
        Lead::Pending {
            key: "g",
            label: "go to",
        }
    } else {
        Lead::None
    };
    footer(&app.hints(), lead, Some(cols), palette)
}

/// The columns the shown list needs to draw every row whole, borders and
/// marker included.
fn natural_width(app: &App, palette: &Palette) -> usize {
    const ROOM: usize = 400;
    let visible = app.visible();
    let widest = match app.current() {
        Tab::Changes => {
            let rows = app.snapshot.changes.as_ref().expect("a changes view");
            visible
                .iter()
                .map(|&at| change_row(&rows[at], false, ROOM, "", palette).width())
                .max()
        }
        Tab::Drift => {
            let rows = &app.snapshot.drift.as_ref().expect("a drift view").rows;
            visible
                .iter()
                .map(|&at| drift_row(&rows[at], false, ROOM, "", palette).width())
                .max()
        }
        Tab::Mappings => Some(MappingsLayout::of(app, &visible, ROOM, palette).natural),
        Tab::Config => {
            let config = app.config_lines();
            visible
                .iter()
                .map(|&at| config_row(&config[at], ROOM / 2, ROOM, "", palette).width())
                .max()
        }
    };
    widest.unwrap_or(0).max(10) + 6
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Beside,
    Below,
}

/// Where the list and the detail go. The list's region depends on the body
/// and its row count only, never on the selected row, so moving the cursor
/// never moves the list (ADR 0012). Beside, the detail takes the width given
/// to it and hugs its rows while the list keeps the body's height. Below, the
/// list hugs its rows up to half the body, never fewer than five, and the
/// detail hugs its rows in what is left; a detail left with no row of its own
/// is not drawn.
fn split(
    body: Rect,
    pane: Option<Pane>,
    pane_width: u16,
    (rows, fixed): (u16, u16),
    pane_wanted: u16,
) -> (Rect, Option<Rect>) {
    match pane {
        None => (body, None),
        Some(Pane::Beside) => {
            let list = Rect {
                width: body.width.saturating_sub(pane_width + 1),
                ..body
            };
            let beside = Rect {
                x: body.x + list.width + 1,
                width: pane_width,
                height: pane_wanted.min(body.height),
                ..body
            };
            (list, Some(beside))
        }
        Some(Pane::Below) => {
            let cap = body.height.saturating_sub(fixed).max(1);
            let shown = rows.min((cap / 2).max(5)).min(cap);
            let pane_height = pane_wanted.min(body.height.saturating_sub(fixed + shown));
            if pane_height < 3 {
                return (body, None);
            }
            let list = Rect {
                height: shown + fixed,
                ..body
            };
            let below = Rect {
                y: body.y + list.height,
                height: pane_height,
                ..body
            };
            (list, Some(below))
        }
    }
}

/// The counts that stand in the header on every view, each spelled with its
/// word: how much would change by kind, or which way the two sides lean, and
/// how many mappings are broken.
fn header_counts(app: &App, palette: &Palette) -> Vec<Span<'static>> {
    let snapshot = &app.snapshot;
    let mut parts: Vec<Span<'static>> = Vec::new();
    // Before the first read lands only the configuration's own facts are known.
    if !app.landed {
    } else if let Some(drift) = &snapshot.drift {
        for lean in [Lean::Push, Lean::Pull, Lean::Conflict, Lean::Unknown] {
            let count = drift.count(lean);
            if count > 0 {
                parts.push(Span::styled(
                    format!("{count} {}", lean.word()),
                    palette.lean(lean),
                ));
            }
        }
        if parts.is_empty() {
            parts.push(Span::styled("in sync", palette.muted()));
        }
    } else {
        for kind in [Kind::Added, Kind::Modified, Kind::Removed] {
            let count = snapshot.count(kind);
            if count > 0 {
                parts.push(Span::styled(
                    format!("{count} {}", kind.word()),
                    palette.change(kind),
                ));
            }
        }
        if parts.is_empty() {
            parts.push(Span::styled("no differences", palette.muted()));
        }
    }
    if snapshot.invalid_count() > 0 {
        parts.push(Span::styled(
            format!(
                "{} {} invalid",
                palette.icons.invalid.trim_end(),
                snapshot.invalid_count()
            ),
            palette.invalid(),
        ));
    }
    let mut spans = Vec::new();
    for part in parts {
        if !spans.is_empty() {
            spans.push(Span::styled(" · ", palette.muted()));
        }
        spans.push(part);
    }
    spans
}

/// The same counts as marks, for a header row too short to spell them.
fn header_marks(app: &App, palette: &Palette) -> Vec<Span<'static>> {
    let snapshot = &app.snapshot;
    let mut spans = Vec::new();
    if !app.landed {
    } else if let Some(drift) = &snapshot.drift {
        for lean in [Lean::Push, Lean::Pull, Lean::Conflict, Lean::Unknown] {
            let count = drift.count(lean);
            if count > 0 {
                if !spans.is_empty() {
                    spans.push(Span::raw(" "));
                }
                spans.push(Span::styled(
                    format!("{count} {}", lean.word()),
                    palette.lean(lean),
                ));
            }
        }
        if spans.is_empty() {
            spans.push(Span::styled("in sync", palette.muted()));
        }
    } else {
        spans = change_count(
            snapshot.count(Kind::Added),
            snapshot.count(Kind::Modified),
            snapshot.count(Kind::Removed),
            palette,
        );
    }
    if snapshot.invalid_count() > 0 {
        if !spans.is_empty() {
            spans.push(Span::styled(" · ", palette.muted()));
        }
        spans.push(Span::styled(
            format!(
                "{} {} invalid",
                palette.icons.invalid.trim_end(),
                snapshot.invalid_count()
            ),
            palette.invalid(),
        ));
    }
    spans
}

/// What follows a panel's name on its title row, after the separator.
pub(super) fn draw_title_meta(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    meta: &str,
    style: Style,
) {
    let meta = format!("· {meta} ");
    let lead = 1 + width(title) + 2;
    if lead + width(&meta) + 1 > area.width as usize || area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(Line::styled(meta.clone(), style)),
        Rect {
            x: area.x + lead as u16,
            y: area.y,
            width: width(&meta) as u16,
            height: 1,
        },
    );
}

fn shown_caveats(app: &App, tall: bool) -> Vec<String> {
    if app.tab == 0 && tall {
        app.snapshot.caveats.iter().take(3).cloned().collect()
    } else {
        Vec::new()
    }
}

fn empty_hint(app: &App) -> String {
    if !app.search.is_empty() {
        return "No rows match the filter.".to_string();
    }
    match app.current() {
        Tab::Changes | Tab::Mappings if app.snapshot.mappings.is_empty() => {
            "No mappings configured for this direction.".to_string()
        }
        Tab::Drift | Tab::Changes => "Everything is in sync.".to_string(),
        Tab::Mappings => "No mappings configured for this direction.".to_string(),
        Tab::Config => "Nothing to show.".to_string(),
    }
}

/// What a view's rows are, as its title counts them.
fn noun(tab: Tab, count: usize) -> &'static str {
    match (tab, count == 1) {
        (Tab::Changes, true) => "change",
        (Tab::Changes, false) => "changes",
        (Tab::Drift, true) => "file",
        (Tab::Drift, false) => "files",
        (Tab::Mappings, true) => "mapping",
        (Tab::Mappings, false) => "mappings",
        (Tab::Config, true) => "setting",
        (Tab::Config, false) => "settings",
    }
}

fn render_list(frame: &mut Frame, area: Rect, app: &mut App, tall: bool, palette: &Palette) {
    let visible = app.visible();
    let shown = app.visible_count();
    let base = if app.search.is_empty() {
        format!("{shown} {}", noun(app.current(), shown))
    } else {
        let total = app.total();
        format!("{shown}/{total} {}", noun(app.current(), total))
    };
    let overlaid = !matches!(app.mode, Mode::List);
    let focus = if overlaid { Focus::Idle } else { Focus::Held };
    let mut block = panel(title_with_query(&base, &app.search), focus, palette);

    // The count slot never lies: a read in flight and a read that failed
    // have counted nothing, so neither shows a number or the rows of the
    // read before.
    let outcome = if app.loading {
        Some((
            "loading".to_string(),
            palette.muted(),
            PanelState::Loading { tick: app.tick },
        ))
    } else {
        app.failure.clone().map(|failure| {
            let glyph = palette.glyph(crate::ui::tokens::GLYPH_LEVEL_ERROR);
            (
                format!("{glyph} count unknown"),
                palette.style(crate::ui::tokens::ERROR),
                PanelState::Failed(failure),
            )
        })
    };
    if let Some((slot, style, state)) = outcome {
        // The name alone is the title; the outcome is its meta.
        let name = app.current().word();
        render_panel_state(frame, area, panel(name, focus, palette), &state, palette);
        draw_title_meta(frame, area, name, &slot, style);
        return;
    }

    let caveats = shown_caveats(app, tall);
    if visible.is_empty() && caveats.is_empty() {
        let state = PanelState::Empty {
            hint: Some(empty_hint(app)),
        };
        render_panel_state(frame, area, block, &state, palette);
        return;
    }

    let inner = block.inner(area);
    let cursor = app.cursor();
    // A list longer than its panel is one window onto its rows, and the top
    // border counts the rows out of sight (ADR 0020). The window is stood
    // before the border is drawn, so the counts are this frame's.
    let headed = app.current() == Tab::Mappings && !visible.is_empty() && tall;
    let room = (inner.height as usize).saturating_sub(caveats.len() + usize::from(headed));
    let window = app.stand(room);
    let app = &*app;
    if let Some(counts) = app.window().indicator(palette) {
        block = block.title_top(counts.right_aligned());
    }
    frame.render_widget(block, area);

    let mut top = inner.y;
    let mut take_row = |lines: Vec<Line<'static>>, frame: &mut Frame| {
        for line in lines {
            if top < inner.y + inner.height {
                frame.render_widget(
                    Paragraph::new(line),
                    Rect {
                        y: top,
                        height: 1,
                        ..inner
                    },
                );
                top += 1;
            }
        }
    };
    take_row(
        caveats
            .iter()
            .map(|text| {
                caveat(
                    &truncate(text, inner.width.saturating_sub(2) as usize, palette),
                    palette,
                )
            })
            .collect(),
        frame,
    );

    let row_width = inner.width.saturating_sub(2) as usize;
    let query = app.search.query.as_str();
    let layout = MappingsLayout::of(app, &visible, row_width, palette);
    if headed {
        take_row(vec![layout.header(palette)], frame);
    }
    let rows_area = Rect {
        y: top,
        height: (inner.y + inner.height).saturating_sub(top),
        ..inner
    };
    if visible.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::styled(empty_hint(app), palette.muted()))
                .alignment(Alignment::Center),
            rows_area,
        );
        return;
    }

    let config = app.config_lines();
    let key_width = config
        .iter()
        .map(|line| match line {
            ConfigLine::Pair(key, _) => width(key),
            ConfigLine::Heading(_) | ConfigLine::Gap => 0,
        })
        .max()
        .unwrap_or(0)
        .min(row_width / 2);
    // Only the rows in the window are built.
    let items: Vec<ListItem> = visible[window.clone()]
        .iter()
        .map(|&at| {
            ListItem::new(match app.current() {
                Tab::Changes => {
                    let row = &app.snapshot.changes.as_ref().expect("a changes view")[at];
                    change_row(
                        row,
                        app.ticked.contains(&row.change.dest),
                        row_width,
                        query,
                        palette,
                    )
                }
                Tab::Drift => {
                    let row = &app.snapshot.drift.as_ref().expect("a drift view").rows[at];
                    drift_row(
                        row,
                        app.ticked.contains(&row.local),
                        row_width,
                        query,
                        palette,
                    )
                }
                Tab::Mappings => layout.row(&app.snapshot.mappings[at], query, palette),
                Tab::Config => config_row(&config[at], key_width, row_width, query, palette),
            })
        })
        .collect();
    // A list that lost the keyboard keeps its marker and its weight, without
    // the fill.
    let list = List::new(items)
        .highlight_symbol("▌ ")
        .highlight_spacing(HighlightSpacing::Always)
        .highlight_style(if overlaid {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            palette.selection()
        });
    let mut state = ListState::default();
    state.select(
        cursor
            .checked_sub(window.start)
            .filter(|at| *at < window.len()),
    );
    frame.render_stateful_widget(list, rows_area, &mut state);
}

/// A path as the list shows it: the filter's matches painted when there is a
/// query, its variable segments in bold otherwise.
fn path_spans(
    path: &str,
    max: usize,
    base: Style,
    query: &str,
    palette: &Palette,
) -> Vec<Span<'static>> {
    if query.is_empty() {
        return path_cell(path, max, base);
    }
    highlight(&truncate_middle(path, max), query, base, palette)
}

fn change_row(
    row: &Row,
    ticked: bool,
    max: usize,
    query: &str,
    palette: &Palette,
) -> Line<'static> {
    let check = tick(ticked, palette);
    let mark = change_mark(row.change.kind, palette);
    let tag = if row.orphan { " (orphan)" } else { "" };
    let lead = check.width() + 1 + mark.width() + 1;
    let room = max.saturating_sub(lead + tag.len());
    let mut spans = vec![check, Span::raw(" "), mark, Span::raw(" ")];
    spans.extend(path_spans(
        &row.change.display,
        room,
        palette.change(row.change.kind),
        query,
        palette,
    ));
    if row.orphan {
        spans.push(Span::styled(tag, palette.muted()));
    }
    Line::from(spans)
}

fn drift_row(
    row: &DriftRow,
    ticked: bool,
    max: usize,
    query: &str,
    palette: &Palette,
) -> Line<'static> {
    let check = tick(ticked, palette);
    let lead = check.width() + 1 + 8 + 1;
    let room = max.saturating_sub(lead);
    let path_width = width(&row.display).min(room);
    let mut spans = vec![
        check,
        Span::raw(" "),
        lean_word(row.lean, palette),
        Span::raw(" "),
    ];
    spans.extend(path_spans(
        &row.display,
        room,
        Style::default(),
        query,
        palette,
    ));
    // The reason gives way whole before the path is cut.
    let left = room.saturating_sub(path_width);
    if left >= width(row.reason) + 2 {
        spans.push(Span::styled(format!("  {}", row.reason), palette.muted()));
    }
    Line::from(spans)
}

fn config_row(
    line: &ConfigLine,
    key_width: usize,
    max: usize,
    query: &str,
    palette: &Palette,
) -> Line<'static> {
    match line {
        ConfigLine::Gap => Line::raw(""),
        ConfigLine::Heading(text) => Line::from(Span::styled(*text, heading(palette))),
        ConfigLine::Pair(key, value) => {
            let mut spans = Vec::new();
            let lead = if key.is_empty() { 0 } else { key_width + 2 };
            if lead > 0 {
                spans.push(Span::styled(
                    format!("{:<lead$}", truncate_middle(key, key_width)),
                    palette.muted(),
                ));
            }
            let style = if value == "not set" {
                palette.invalid()
            } else {
                Style::default()
            };
            spans.extend(path_spans(
                value,
                max.saturating_sub(lead),
                style,
                query,
                palette,
            ));
            Line::from(spans)
        }
    }
}

/// A column header and a section header: the accent, in bold.
fn heading(palette: &Palette) -> Style {
    Style::default()
        .fg(cli_ui::Theme::accent(palette))
        .add_modifier(Modifier::BOLD)
}

/// The mappings table solved at a width: which fields it shows and how wide.
/// Fields give way whole, in a fixed order, before a path is cut.
struct MappingsLayout {
    shown: Flags,
    gutter: bool,
    scope: usize,
    path: usize,
    dest: usize,
    counts: usize,
    /// The columns every field takes drawn whole, before any gives way.
    natural: usize,
}

impl MappingsLayout {
    fn of(app: &App, visible: &[usize], max: usize, palette: &Palette) -> MappingsLayout {
        let mut layout = MappingsLayout {
            shown: Flags::default(),
            gutter: false,
            scope: 0,
            path: 0,
            dest: 0,
            counts: 0,
            natural: 0,
        };
        if app.current() != Tab::Mappings {
            return layout;
        }
        let rows: Vec<&MappingView> = visible
            .iter()
            .map(|&at| &app.snapshot.mappings[at])
            .collect();
        layout.shown = rows
            .iter()
            .fold(Flags::default(), |all, row| all.union(row.flags));
        let gutter_width: usize = flag_gutter(layout.shown, layout.shown, palette)
            .iter()
            .map(Span::width)
            .sum();
        layout.gutter = gutter_width > 0 && gutter_width <= max / 4;
        let scoped = rows.iter().filter(|row| row.scope.rooted).count() >= 2;
        let cells = |row: &MappingView| -> (String, Option<String>) {
            if scoped {
                (row.scope.path.clone(), row.scope.dest.clone())
            } else {
                (row.src.clone(), Some(row.dest.clone()))
            }
        };
        if scoped {
            let widest = rows
                .iter()
                .map(|row| width(&row.scope.label))
                .max()
                .unwrap_or(0);
            layout.scope = widest.max(5).min(max / 3) + 2;
        }
        let path = rows
            .iter()
            .map(|row| width(&cells(row).0))
            .max()
            .unwrap_or(4);
        let dest = rows
            .iter()
            .filter_map(|row| cells(row).1)
            .map(|dest| width(&dest) + 4)
            .max()
            .unwrap_or(0);
        if app.snapshot.changes.is_some() && max >= 64 {
            layout.counts = rows
                .iter()
                .map(|row| {
                    change_count(row.added, row.modified, row.removed, palette)
                        .iter()
                        .map(Span::width)
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0)
                .max(7)
                + 2;
        }
        let gutter = if layout.gutter { gutter_width } else { 0 };
        let room = max.saturating_sub(gutter + layout.scope + layout.counts);
        layout.natural = gutter_width + layout.scope + path + 2 + dest + layout.counts;
        if dest > 0 && path + 2 + dest <= room {
            layout.path = path + 2;
            layout.dest = dest;
        } else if dest > 0 && room >= 40 {
            layout.path = (room / 2).min(path + 2);
            layout.dest = room - layout.path;
        } else {
            layout.path = room.min(path + 2);
        }
        // The counts stand at the right edge, so the field before them takes
        // the room left over.
        if layout.counts > 0 {
            if layout.dest > 0 {
                layout.dest = room - layout.path;
            } else {
                layout.path = room;
            }
        }
        layout
    }

    fn scoped(&self) -> bool {
        self.scope > 0
    }

    fn header(&self, palette: &Palette) -> Line<'static> {
        let gutter: usize = if self.gutter {
            flag_gutter(self.shown, self.shown, palette)
                .iter()
                .map(Span::width)
                .sum()
        } else {
            0
        };
        let flags = if gutter > "FLAGS".len() { "FLAGS" } else { "" };
        let mut text = format!("  {flags:<gutter$}");
        if self.scoped() {
            text.push_str(&format!("{:<w$}", "SCOPE", w = self.scope));
            text.push_str(&format!("{:<w$}", "PATH", w = self.path));
        } else {
            text.push_str(&format!("{:<w$}", "SOURCE", w = self.path));
        }
        if self.dest > 0 {
            text.push_str(&format!("{:<w$}", "DESTINATION", w = self.dest));
        }
        if self.counts > 0 {
            text.push_str("CHANGES");
        }
        Line::from(Span::styled(text, heading(palette)))
    }

    fn row(&self, row: &MappingView, query: &str, palette: &Palette) -> Line<'static> {
        let mut spans = Vec::new();
        if self.gutter {
            spans.extend(flag_gutter(row.flags, self.shown, palette));
        }
        // Only an invalid mapping's text is painted; every other row keeps
        // the terminal's own foreground.
        let style = if row.flags.invalid {
            palette.invalid()
        } else {
            Style::default()
        };
        let pad = |spans: &mut Vec<Span<'static>>, from: usize, to: usize| {
            let used: usize = spans[from..].iter().map(Span::width).sum();
            spans.push(Span::raw(" ".repeat(to.saturating_sub(used))));
        };
        let (path, dest) = if self.scoped() {
            let from = spans.len();
            let label = truncate(&row.scope.label, self.scope.saturating_sub(2), palette);
            let quiet = row.scope.label.contains('→');
            spans.push(Span::styled(
                label,
                if quiet { palette.muted() } else { style },
            ));
            pad(&mut spans, from, self.scope);
            (row.scope.path.clone(), row.scope.dest.clone())
        } else {
            (row.src.clone(), Some(row.dest.clone()))
        };
        let from = spans.len();
        spans.extend(path_spans(
            &path,
            self.path.saturating_sub(2),
            style,
            query,
            palette,
        ));
        if self.dest > 0 || self.counts > 0 {
            pad(&mut spans, from, self.path);
        }
        if self.dest > 0 {
            let from = spans.len();
            if let Some(dest) = dest {
                spans.push(Span::styled("→ ", palette.muted()));
                spans.extend(path_spans(
                    &dest,
                    self.dest.saturating_sub(4),
                    style,
                    query,
                    palette,
                ));
            }
            if self.counts > 0 {
                pad(&mut spans, from, self.dest);
            }
        }
        if self.counts > 0 {
            spans.extend(change_count(row.added, row.modified, row.removed, palette));
        }
        Line::from(spans)
    }
}

/// One labelled row of a detail: the label in secondary text, then the value.
fn fact(key: &str, value: Vec<Span<'static>>, palette: &Palette) -> Line<'static> {
    let mut spans = vec![Span::styled(format!("{key:<LABEL$}"), palette.muted())];
    spans.extend(value);
    Line::from(spans)
}

fn words(value: impl Into<String>, style: Style) -> Vec<Span<'static>> {
    vec![Span::styled(value.into(), style)]
}

/// A flag's entries, one to a row under one label, each behind the flag's mark.
fn marked(
    key: &str,
    icon: &str,
    mark: Style,
    entries: &[String],
    palette: &Palette,
) -> Vec<Line<'static>> {
    let icon = icon.trim_end();
    entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            let mut value = Vec::new();
            if !icon.is_empty() {
                value.push(Span::styled(format!("{icon} "), mark));
            }
            value.push(Span::raw(entry.clone()));
            fact(if at == 0 { key } else { "" }, value, palette)
        })
        .collect()
}

fn selected_name(app: &App) -> Option<String> {
    match app.selected() {
        Selected::None => None,
        Selected::Mapping(mapping) => Some(mapping.label()),
        Selected::Change(row) => Some(row.change.display.clone()),
        Selected::Drift(row) => Some(row.display.clone()),
    }
}

/// The detail's lines in `room` rows. A diff too long for them shows the
/// whole hunks that fit and counts the rest, never stopping inside a hunk;
/// when not even the first hunk fits, the lines are cut and the last says
/// how many lie below.
fn fit_hunks(mut lines: Vec<Line<'static>>, room: usize, palette: &Palette) -> Vec<Line<'static>> {
    if lines.len() <= room {
        return lines;
    }
    let text = |line: &Line| -> String { line.spans.iter().map(|s| s.content.as_ref()).collect() };
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            text(line)
                .chars()
                .skip(LABEL)
                .collect::<String>()
                .starts_with("@@ ")
        })
        .map(|(at, _)| at)
        .collect();
    let end_of = |hunk: usize| starts.get(hunk + 1).copied().unwrap_or(lines.len());
    let whole = (0..starts.len())
        .take_while(|&hunk| end_of(hunk) < room)
        .count();
    let last = if whole == 0 {
        let more = lines.len() - room + 1;
        lines.truncate(room.saturating_sub(1));
        format!("… {more} more · enter shows all")
    } else {
        let left = starts.len() - whole;
        lines.truncate(starts[whole]);
        format!("+{left} hunk{} · enter", crate::plan::plural(left))
    };
    lines.push(Line::from(vec![
        Span::raw(" ".repeat(LABEL)),
        Span::styled(last, palette.muted()),
    ]));
    lines
}

/// An overlay's lines in `room` rows: one too long counts what lies below.
fn counted(mut lines: Vec<Line<'static>>, room: usize, palette: &Palette) -> Vec<Line<'static>> {
    if lines.len() > room && room > 0 {
        let kept = room - 1;
        let more = lines.len() - kept;
        lines.truncate(kept);
        lines.push(Line::styled(format!("… {more} more"), palette.muted()));
    }
    lines
}

/// A line that does not fit `max` cells, ended on an ellipsis.
fn cut(line: Line<'static>, max: usize) -> Line<'static> {
    if line.width() <= max || max == 0 {
        return line;
    }
    let mut room = max - 1;
    let mut spans = Vec::new();
    for span in line.spans {
        if room == 0 {
            break;
        }
        let kept: String = span.content.chars().take(room).collect();
        room -= width(&kept).min(room);
        spans.push(Span::styled(kept, span.style));
    }
    if let Some(last) = spans.last_mut() {
        last.content = format!("{}…", last.content.trim_end()).into();
    }
    Line::from(spans)
}

/// A detail row broken at spaces to `max` cells, each further row under the
/// value column.
fn wrapped(line: Line<'static>, max: usize) -> Vec<Line<'static>> {
    if line.width() <= max || max <= LABEL + 8 {
        return vec![line];
    }
    let cells: Vec<(char, Style)> = line
        .spans
        .iter()
        .flat_map(|span| span.content.chars().map(|c| (c, span.style)))
        .collect();
    let row = |cells: &[(char, Style)]| {
        Line::from(
            cells
                .iter()
                .map(|(c, style)| Span::styled(c.to_string(), *style))
                .collect::<Vec<_>>(),
        )
    };
    let mut rows = Vec::new();
    let mut rest = &cells[..];
    let mut room = max;
    while rest.len() > room {
        let cut = rest[..room]
            .iter()
            .rposition(|(c, _)| *c == ' ')
            .filter(|at| *at > if rows.is_empty() { LABEL } else { 0 })
            .unwrap_or(room);
        let mut head: Vec<(char, Style)> = Vec::new();
        if !rows.is_empty() {
            head.extend(std::iter::repeat_n((' ', Style::default()), LABEL));
        }
        head.extend_from_slice(&rest[..cut]);
        rows.push(row(&head));
        rest = &rest[cut..];
        while rest.first().is_some_and(|(c, _)| *c == ' ') {
            rest = &rest[1..];
        }
        room = max - LABEL;
    }
    if !rest.is_empty() {
        let mut tail: Vec<(char, Style)> = Vec::new();
        if !rows.is_empty() {
            tail.extend(std::iter::repeat_n((' ', Style::default()), LABEL));
        }
        tail.extend_from_slice(rest);
        rows.push(row(&tail));
    }
    rows
}

/// What each lean means for the next sync.
fn lean_means(lean: Lean) -> &'static str {
    match lean {
        Lean::Push => "the machine is ahead; a push would carry it to the mirror",
        Lean::Pull => "the mirror is ahead; a pull would carry it to the machine",
        Lean::Conflict => "both sides changed since the last sync",
        Lean::Unknown => "the sides differ and neither is known to be ahead",
    }
}

/// The mapping a row belongs to: its flags, then its scope and the path under it.
fn mapping_cell(owner: &MappingView, room: usize, palette: &Palette) -> Vec<Span<'static>> {
    let mut spans = flag_gutter(owner.flags, owner.flags, palette);
    let used: usize = spans.iter().map(Span::width).sum();
    let name = if owner.scope.rooted {
        format!("{}  {}", owner.scope.label, owner.scope.path)
    } else {
        owner.label()
    };
    spans.push(Span::raw(truncate_middle(&name, room.saturating_sub(used))));
    spans
}

/// The run's view of the two-way mapping a drift row belongs to.
fn drift_owner<'a>(app: &'a App, row: &DriftRow) -> Option<&'a MappingView> {
    let mapping = app.snapshot.drift.as_ref()?.mappings.get(row.mapping)?;
    app.snapshot.mappings.iter().find(|view| {
        (view.real_src == mapping.src() && view.real_dest == mapping.dest())
            || (view.real_src == mapping.dest() && view.real_dest == mapping.src())
    })
}

/// Everything known about the selected row: what it is, which mapping it
/// belongs to, and for a file, what would change inside it. A path is cut in
/// its middle to `max` cells. `full` adds the two files a row stands for.
fn detail(app: &App, palette: &Palette, max: usize, full: bool) -> Vec<Line<'static>> {
    let plain = Style::default();
    let room = max.saturating_sub(LABEL);
    let path = |app: &App, path: &str| truncate_middle(&app.snapshot.short(path), room);
    let mut lines = match app.selected() {
        Selected::None => return Vec::new(),
        Selected::Mapping(mapping) => {
            let icons = &palette.icons;
            let mut lines = vec![
                fact(
                    "src",
                    words(truncate_middle(&mapping.real_src, room), plain),
                    palette,
                ),
                fact(
                    "dest",
                    words(truncate_middle(&mapping.real_dest, room), plain),
                    palette,
                ),
            ];
            if let Some((reason, fix)) = &mapping.invalid {
                lines.extend(marked(
                    "invalid",
                    &icons.invalid,
                    palette.invalid(),
                    std::slice::from_ref(reason),
                    palette,
                ));
                lines.push(fact("fix", words(*fix, plain), palette));
            }
            if mapping.flags.force {
                lines.extend(marked(
                    "force",
                    &icons.force,
                    palette.force(),
                    &["the destination is overwritten from the source".to_string()],
                    palette,
                ));
            }
            lines.extend(marked(
                "only",
                &icons.only,
                palette.muted(),
                &mapping.only,
                palette,
            ));
            lines.extend(marked(
                "ignore",
                &icons.ignore,
                palette.muted(),
                &mapping.ignore,
                palette,
            ));
            lines.extend(marked(
                "hooks",
                &icons.hook,
                palette.muted(),
                &mapping.hooks,
                palette,
            ));
            if app.snapshot.changes.is_some() && mapping.invalid.is_none() {
                lines.push(fact(
                    "changes",
                    change_count(mapping.added, mapping.modified, mapping.removed, palette),
                    palette,
                ));
            }
            return if full {
                lines
            } else {
                lines
                    .into_iter()
                    .flat_map(|line| wrapped(line, max))
                    .collect()
            };
        }
        Selected::Change(row) => {
            let kind = row.change.kind;
            let mut lines = vec![fact(
                "path",
                path_cell(&row.change.display, room, palette.change(kind)),
                palette,
            )];
            let mut what = vec![
                change_mark(kind, palette),
                Span::raw(" "),
                Span::styled(kind.word(), palette.change(kind)),
            ];
            if row.orphan {
                what.push(Span::styled(" (orphan)", palette.change(kind)));
            }
            lines.push(fact("kind", what, palette));
            if row.orphan {
                lines.push(fact(
                    "",
                    words(
                        "tracked by a previous pull, no longer matched",
                        palette.muted(),
                    ),
                    palette,
                ));
            }
            if full {
                if kind != Kind::Removed {
                    lines.push(fact(
                        "from",
                        words(path(app, &row.change.src), plain),
                        palette,
                    ));
                }
                lines.push(fact(
                    "to",
                    words(path(app, &row.change.dest), plain),
                    palette,
                ));
            }
            if let Some(owner) = app.snapshot.owner(row) {
                lines.push(fact("mapping", mapping_cell(owner, room, palette), palette));
            }
            lines
        }
        Selected::Drift(row) => {
            let mut lines = vec![
                fact("path", path_cell(&row.display, room, plain), palette),
                fact(
                    "lean",
                    vec![
                        Span::styled(row.lean.word(), palette.lean(row.lean)),
                        Span::raw(format!(" — {}", lean_means(row.lean))),
                    ],
                    palette,
                ),
                fact("why", words(row.reason, palette.muted()), palette),
            ];
            if full {
                lines.push(fact(
                    "machine",
                    words(path(app, &row.local), plain),
                    palette,
                ));
                lines.push(fact(
                    "mirror",
                    words(path(app, &row.remote), plain),
                    palette,
                ));
            }
            if let Some(owner) = drift_owner(app, row) {
                lines.push(fact("mapping", mapping_cell(owner, room, palette), palette));
            }
            lines
        }
    };
    if !full {
        lines = lines
            .into_iter()
            .flat_map(|line| wrapped(line, max))
            .collect();
    }
    match app.diff() {
        Some((Some(diff), _)) if !diff.lines.is_empty() => {
            lines.push(Line::raw(""));
            for (at, line) in diff.lines.iter().enumerate() {
                let mut spans = vec![Span::styled(
                    format!("{:<LABEL$}", if at == 0 { "diff" } else { "" }),
                    palette.muted(),
                )];
                spans.extend(diff_line(line, palette).spans);
                lines.push(Line::from(spans));
            }
        }
        // The same word the list's count slot says while its read is out.
        Some((None, _)) => {
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![
                Span::styled(format!("{:<LABEL$}", "diff"), palette.muted()),
                Span::styled("loading", palette.muted()),
            ]));
        }
        _ => {}
    }
    lines
}

fn render_describe(
    frame: &mut Frame,
    body: Rect,
    app: &mut App,
    lines: Vec<Line<'static>>,
    palette: &Palette,
) {
    let mut title = format!("{} of {}", app.cursor() + 1, app.visible().len());
    if let Some(ticked) = app.cursor_ticked() {
        title = format!("{} {title}", tick(ticked, palette).content);
    }
    let mut block = panel(title.clone(), Focus::Held, palette);
    let inner = block.inner(body);
    let height = inner.height as usize;
    let Some(scroll) = app.full_window() else {
        return;
    };
    // The same window as a list's, with no cursor to follow, and the same
    // counts on the top border (ADR 0020).
    let window = scroll.fit(None, lines.len(), height);
    if let Some(counts) = scroll.indicator(palette) {
        block = block.title_top(counts.right_aligned());
    }
    frame.render_widget(block, body);
    draw_title_meta(frame, body, &title, "esc back", palette.muted());
    let shown: Vec<Line> = lines
        .into_iter()
        .skip(window.start)
        .take(window.len())
        .collect();
    frame.render_widget(Paragraph::new(shown), inner);
}

/// The one overlay: centred on the body, clearing what is behind it, never
/// narrower than the floor unless the pane is.
fn overlay(body: Rect, wanted_width: u16, wanted_height: u16) -> Rect {
    let width = wanted_width.min(body.width);
    let height = wanted_height.min(body.height);
    Rect {
        x: body.x + (body.width - width) / 2,
        y: body.y + (body.height - height) / 2,
        width,
        height,
    }
}

fn render_confirm(
    frame: &mut Frame,
    body: Rect,
    requests: &[Request],
    left: &[(Lean, usize)],
    palette: &Palette,
) {
    let files = |direction: Direction| -> usize {
        requests
            .iter()
            .filter(|request| request.direction == direction)
            .map(|request| request.rows.len())
            .sum()
    };
    let total = files(Direction::Pull) + files(Direction::Push);
    let row = |word: &str, count: usize, rest: &str| {
        Line::raw(format!(
            "{word:<10}{count} file{} {rest}",
            crate::plan::plural(count)
        ))
    };
    let mut lines = vec![
        Line::styled(
            format!("apply {total} file{}?", crate::plan::plural(total)),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Line::raw(""),
    ];
    if files(Direction::Pull) > 0 {
        lines.push(row("pull", files(Direction::Pull), "to this machine"));
    }
    if files(Direction::Push) > 0 {
        lines.push(row("push", files(Direction::Push), "to the mirror"));
    }
    for (lean, count) in left {
        lines.push(row(lean.word(), *count, "left alone"));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled("nothing is written until y", palette.muted()));
    let widest = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let area = overlay(body, (widest + 6).max(MIN_WIDTH), lines.len() as u16 + 2);
    let block = panel("apply", Focus::Held, palette);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let shown = counted(lines, inner.height as usize, palette);
    frame.render_widget(Paragraph::new(shown), inner);
}

/// What an apply left unfinished: the writes that failed, each with its cause,
/// then every hook that ran with what a failed one printed.
fn render_done(frame: &mut Frame, body: Rect, applied: &Applied, palette: &Palette) {
    let error = palette.style(tokens::ERROR);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let max = body.width.saturating_sub(4) as usize;
    let word = |word: &str, style: Style| Span::styled(format!("{word:<8}"), style);
    let under = |text: &str, style: Style| {
        Line::from(vec![
            Span::raw(" ".repeat(8)),
            Span::styled(truncate(text, max.saturating_sub(8), palette), style),
        ])
    };
    let mut failures = Vec::new();
    for failure in &applied.failures {
        failures.push(Line::from(vec![
            word("failed", error.patch(bold)),
            Span::raw(truncate(&failure.path, max.saturating_sub(8), palette)),
        ]));
        failures.push(under(&failure.cause, error));
        if let Some(advice) = failure.advice {
            failures.push(under(advice, palette.muted()));
        }
    }
    let mut hooks = Vec::new();
    for hook in &applied.hooks {
        let state = if hook.succeeded {
            word("ran", palette.style(tokens::NOTICE_SUCCESS))
        } else {
            word("failed", error.patch(bold))
        };
        hooks.push(Line::from(vec![
            state,
            Span::raw(truncate(&hook.command, max.saturating_sub(8), palette)),
        ]));
        if !hook.succeeded {
            for line in hook.stderr.lines() {
                hooks.push(under(&format!("| {line}"), palette.muted()));
            }
        }
    }
    let count = |n: usize, noun: &str| format!("{n} {noun}{}", crate::plan::plural(n));
    let sections = [
        (
            count(applied.failures.len(), "write"),
            "failed".to_string(),
            failures,
        ),
        (
            count(applied.hooks.len(), "hook"),
            format!("{} failed", applied.failed_hooks()),
            hooks,
        ),
    ];
    let mut top = body.y;
    let bottom = body.y + body.height;
    for (title, meta, lines) in sections {
        if lines.is_empty() || top + 3 > bottom {
            continue;
        }
        let height = (lines.len() as u16 + 2).min(bottom - top);
        let area = Rect {
            y: top,
            height,
            ..body
        };
        let block = panel(title.clone(), Focus::Held, palette);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        draw_title_meta(frame, area, &title, &meta, palette.muted());
        let shown: Vec<Line> = lines.into_iter().take(inner.height as usize).collect();
        frame.render_widget(Paragraph::new(shown), inner);
        top += height;
    }
}

/// Every key the view answers, then what its marks mean.
fn render_keys(frame: &mut Frame, body: Rect, app: &App, palette: &Palette) {
    let key = |keys: &'static str, does: &'static str| {
        Line::from(vec![
            Span::styled(format!("{keys:<11}"), heading(palette)),
            Span::raw(does),
        ])
    };
    let mut lines = Vec::new();
    match app.current() {
        Tab::Changes => lines.extend([
            key("space", "tick the row"),
            key("a", "apply ticked rows, or the row under the cursor"),
            key("A", "apply every row"),
            key("r", "keep the destination's version"),
        ]),
        Tab::Drift => lines.extend([
            key("space", "tick the row"),
            key("a", "send each ticked row the way it leans"),
            key("A", "send every row the way it leans"),
            key("p", "send the row as a push"),
            key("l", "send the row as a pull"),
        ]),
        _ => {}
    }
    lines.extend([
        key("j/k", "move"),
        key("^d ^u", "half a page down, up"),
        key("^f ^b", "a page down, up, as pgdn and pgup"),
        key("g g, G", "first, last row"),
        key("/", "filter"),
        key("g t, g T", "next, previous view"),
        key("d", "detail panel"),
        key("enter", "open the row"),
        key("J/K", "next, previous file in the full view"),
    ]);
    if matches!(app.current(), Tab::Changes | Tab::Drift) {
        lines.push(key(
            "space",
            "in the full view, tick it and open the next one",
        ));
    }
    lines.extend([
        key("R", "read everything again"),
        key("f", "fetch the mirror's remote, then read again"),
        key("q", "quit"),
        Line::raw(""),
    ]);
    let legend = |mark: Span<'static>, word: &'static str, means: &'static str| {
        let lead = 2usize.saturating_sub(mark.width());
        Line::from(vec![
            mark,
            Span::raw(format!("{:lead$}{word:<12}", "")),
            Span::styled(means, palette.muted()),
        ])
    };
    let icons = &palette.icons;
    let flag = |icon: &str, style: Style| Span::styled(icon.trim_end().to_string(), style);
    if app.current() == Tab::Drift {
        for lean in [Lean::Push, Lean::Pull, Lean::Conflict, Lean::Unknown] {
            lines.push(Line::from(vec![
                Span::styled(format!("{:<11}", lean.word()), palette.lean(lean)),
                Span::styled(lean_means(lean), palette.muted()),
            ]));
        }
    } else {
        if app.current() == Tab::Mappings {
            lines.extend([
                legend(
                    flag(&icons.force, palette.force()),
                    "force",
                    "replaces the destination wholesale",
                ),
                legend(
                    flag(&icons.invalid, palette.invalid()),
                    "invalid",
                    "skipped: paths can't sync as written",
                ),
                legend(
                    flag(&icons.only, palette.muted()),
                    "only",
                    "narrowed to these paths or patterns",
                ),
                legend(
                    flag(&icons.ignore, palette.muted()),
                    "ignore",
                    "these paths or patterns are skipped",
                ),
                legend(
                    flag(&icons.hook, palette.muted()),
                    "hooks",
                    "commands run after files change",
                ),
            ]);
        }
        lines.extend([
            legend(
                change_mark(Kind::Added, palette),
                "added",
                "created at the destination",
            ),
            legend(
                change_mark(Kind::Modified, palette),
                "modified",
                "rewritten in place at the destination",
            ),
            legend(
                change_mark(Kind::Removed, palette),
                "removed",
                "deleted at the destination",
            ),
        ]);
    }
    let widest = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let room = body.width.saturating_sub(2).min(76);
    let area = overlay(body, (widest + 4).max(64).min(room), lines.len() as u16 + 2);
    let block = panel("keys", Focus::Held, palette);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    draw_title_meta(frame, area, "keys", "? closes", palette.muted());
    let shown: Vec<Line> = counted(lines, inner.height as usize, palette)
        .into_iter()
        .map(|line| cut(line, inner.width as usize))
        .collect();
    frame.render_widget(Paragraph::new(shown), inner);
}

/// The words a configuration that cannot be used is shown with, on the
/// blocking screen and nowhere else: the headline, then the cause, the files
/// read on the way, and that nothing was changed.
pub fn blocking(error: &ConfigError) -> Blocking {
    let missing = error.kind == ConfigErrorKind::Missing;
    let mut detail: Vec<String> = error
        .message
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim_start_matches("Config Error: ").to_string())
        .collect();
    if missing {
        let looked = detail
            .first()
            .and_then(|line| line.split_once(": "))
            .map(|(_, path)| path.to_string())
            .unwrap_or_default();
        detail = vec![
            format!("looked at {looked}"),
            "run `dotsync setup` to write a starter there".to_string(),
        ];
    }
    if error.chain.len() > 1 {
        detail.push(format!("read through: {}", error.chain.join(" → ")));
    }
    detail.push("nothing was changed".to_string());
    Blocking {
        title: "dotsync".to_string(),
        headline: if missing {
            "no configuration found".to_string()
        } else {
            "couldn't read the configuration".to_string()
        },
        detail,
        recovery: Recovery::QuitOnly,
        footnote: missing.then(|| {
            "dotsync setup --source <file> points at one already in your dotfiles".to_string()
        }),
    }
}

pub fn render_blocking_error(frame: &mut Frame, error: &ConfigError, palette: &Palette) {
    let body = render_chrome(
        frame,
        frame.area(),
        Chrome {
            brand: "dotsync",
            title: "setup",
            context: None,
            trailing: None,
            views: None,
            notification: None,
            hints: footer(
                &[Hint::fixed("q", "quit")],
                Lead::None,
                Some(frame.area().width as usize),
                palette,
            ),
        },
        palette,
    );
    render_blocking(frame, body, &blocking(error), palette);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cockpit::app::tests::{World, press, settle};
    use crate::ui::{Depth, Glyph, tokens};
    use cli_ui::GlyphForm;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use toml::Table;

    fn draw(app: &mut App, palette: &Palette, width: u16, height: u16) -> Vec<String> {
        settle(app);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, app, palette)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        draw(app, &Palette::plain(), width, height).join("\n")
    }

    fn pending_push() -> (World, App) {
        let world = World::new();
        world.write("local/nvim/init.lua", "set number\nset wrap\n");
        world.write("mirror/nvim/init.lua", "set number\n");
        world.write("local/zshrc", "x");
        let (_, app) = world.app("push");
        (world, app)
    }

    /// The row under the header, where the views are named, with stars where
    /// the accent's fill begins and ends: the view that is shown.
    fn tab_row(app: &mut App, width: u16) -> String {
        settle(app);
        let palette = Palette::new(Depth::Exact, GlyphForm::Ascii, &Table::new());
        let mut terminal = Terminal::new(TestBackend::new(width, 20)).unwrap();
        terminal.draw(|frame| render(frame, app, &palette)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        let filled =
            |x: u16| x < width && Some(buffer[(x, 1)].bg) == palette.colour(tokens::ACCENT);
        (0..width)
            .map(|x| {
                let edge = filled(x) && (!filled(x + 1) || x == 0 || !filled(x - 1));
                if edge { "*" } else { buffer[(x, 1)].symbol() }
            })
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    /// The footer row of a terminal this wide.
    fn footer_at(app: &mut App, width: u16) -> String {
        draw(app, &Palette::plain(), width, 20)[19].clone()
    }

    /// The text of the row the selection bar is on, inside the list.
    fn selected_row(app: &mut App) -> String {
        draw(app, &Palette::plain(), 100, 20)
            .into_iter()
            .find_map(|line| {
                let row = line.strip_prefix("┃ ▌ ")?.split('┃').next()?;
                Some(row.trim_end().to_string())
            })
            .expect("a row is selected")
    }

    #[test]
    fn the_frame_is_one_header_row_the_tab_row_a_bordered_body_and_one_footer_row() {
        let (_world, mut app) = pending_push();
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(lines[0].starts_with("dotsync  ›  push"), "{}", lines[0]);
        assert!(lines[0].ends_with("1 added · 1 modified"), "{}", lines[0]);
        assert_eq!(lines[1], "[ differences 2 ][ mappings 1 ][ config ]");
        assert!(lines[2].starts_with('┏'), "{}", lines[2]);
        assert!(lines[19].starts_with("[ <?> help ]["), "{}", lines[19]);
    }

    #[test]
    fn gt_moves_to_the_next_view_and_wraps_after_the_last() {
        let (_world, mut app) = pending_push();
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 2*][ mappings 1 ][ config ]"
        );
        press(&mut app, "gt");
        assert_eq!(
            tab_row(&mut app, 100),
            "[ differences 2 ][*mappings 1*][ config ]"
        );
        press(&mut app, "gt");
        assert_eq!(
            tab_row(&mut app, 100),
            "[ differences 2 ][ mappings 1 ][*config*]"
        );
        press(&mut app, "gt");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 2*][ mappings 1 ][ config ]"
        );
    }

    #[test]
    fn g_capital_t_moves_to_the_previous_view_and_wraps_before_the_first() {
        let world = World::new();
        world.write("local/mine", "x");
        let (_, mut app) = world.app("status");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 1*][ mappings 1 ][ config ]"
        );
        press(&mut app, "gT");
        assert_eq!(
            tab_row(&mut app, 100),
            "[ differences 1 ][ mappings 1 ][*config*]"
        );
        press(&mut app, "gT");
        assert_eq!(
            tab_row(&mut app, 100),
            "[ differences 1 ][*mappings 1*][ config ]"
        );
        press(&mut app, "gT");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 1*][ mappings 1 ][ config ]"
        );
    }

    #[test]
    fn gg_jumps_to_the_first_row_and_g_alone_moves_nothing() {
        let world = World::new();
        for name in ["a", "b", "c"] {
            world.write(&format!("local/{name}"), name);
        }
        let (_, mut app) = world.app("push");
        press(&mut app, "G");
        assert!(selected_row(&mut app).ends_with("/mirror/c"));
        press(&mut app, "g");
        assert!(selected_row(&mut app).ends_with("/mirror/c"));
        press(&mut app, "g");
        assert!(selected_row(&mut app).ends_with("/mirror/a"));
    }

    #[test]
    fn g_followed_by_any_other_key_does_nothing_and_is_forgotten() {
        let world = World::new();
        for name in ["a", "b", "c"] {
            world.write(&format!("local/{name}"), name);
        }
        let (_, mut app) = world.app("push");
        press(&mut app, "jgj");
        assert!(selected_row(&mut app).ends_with("/mirror/b"));
        press(&mut app, "t");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 3*][ mappings 1 ][ config ]"
        );
        press(&mut app, "gqg");
        assert!(selected_row(&mut app).ends_with("/mirror/b"));
    }

    #[test]
    fn gg_in_the_full_view_scrolls_to_its_top_and_g_alone_scrolls_nothing() {
        let world = World::new();
        let lines: Vec<String> = (0..80).map(|n| format!("line {n}")).collect();
        world.write("local/long", &lines.join("\n"));
        let (_, mut app) = world.app("push");
        press(&mut app, "\nG");
        let bottom = screen(&mut app, 100, 20);
        assert!(bottom.contains("+line 79"), "{bottom}");
        press(&mut app, "g");
        let above_the_footer = |text: &str| text.rsplit_once('\n').unwrap().0.to_string();
        assert_eq!(
            above_the_footer(&screen(&mut app, 100, 20)),
            above_the_footer(&bottom)
        );
        press(&mut app, "g");
        let top = screen(&mut app, 100, 20);
        assert!(top.contains("+line 0"), "{top}");
        assert!(!top.contains("+line 79"), "{top}");
    }

    #[test]
    fn gt_in_the_full_view_leaves_it_for_the_next_view() {
        let (_world, mut app) = pending_push();
        press(&mut app, "\ngt");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(lines[1], "[ differences 2 ][ mappings 1 ][ config ]");
        assert!(lines[2].starts_with("┏ 1 mapping ━━"), "{}", lines[2]);
        press(&mut app, "\ngT");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(lines[1], "[ differences 2 ][ mappings 1 ][ config ]");
        assert!(lines[2].starts_with("┏ 2 changes ━━"), "{}", lines[2]);
    }

    #[test]
    fn tab_shift_tab_and_digits_leave_the_view_where_it_is() {
        let (_world, mut app) = pending_push();
        press(&mut app, "gt");
        let keys = [
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
        ];
        for key in keys {
            app.on_key(key);
            assert_eq!(
                tab_row(&mut app, 100),
                "[ differences 2 ][*mappings 1*][ config ]",
                "{key:?}"
            );
        }
    }

    #[test]
    fn the_footer_names_g_once_and_the_key_list_names_what_it_goes_to() {
        let world = World::new();
        world.write("local/mine", "x");
        for command in ["status", "push"] {
            let (_, mut app) = world.app(command);
            let lines = draw(&mut app, &Palette::plain(), 100, 40);
            assert_eq!(lines[39].matches("<g>").count(), 1, "{}", lines[39]);
            assert!(lines[39].contains("[ <g> go to ]"), "{}", lines[39]);
            press(&mut app, "?");
            let keys = screen(&mut app, 100, 40);
            assert!(keys.contains("g t, g T   next, previous view"), "{keys}");
            assert!(keys.contains("g g, G     first, last row"), "{keys}");
            assert!(!keys.contains("tab "), "{keys}");
        }
    }

    #[test]
    fn a_pending_g_leads_the_footer_with_the_keys_that_complete_it_until_the_next_key() {
        let (_world, mut app) = pending_push();
        let before = footer_at(&mut app, 100);
        press(&mut app, "g");
        assert_eq!(
            footer_at(&mut app, 100),
            "[ <g> go to ][ <t> next view ][ <T> previous view ][ <g> first row ][ <esc> cancel ]"
        );
        press(&mut app, "\x1b");
        assert_eq!(footer_at(&mut app, 100), before);
        press(&mut app, "gt");
        assert!(footer_at(&mut app, 100).starts_with("[ <?> help ]"));
    }

    #[test]
    fn a_narrow_pending_g_drops_its_completions_before_its_word_and_never_the_way_out() {
        let (_world, mut app) = pending_push();
        press(&mut app, "g");
        assert_eq!(
            footer_at(&mut app, 80),
            "[ <g> go to ][ <t> next view ][ <T> previous view ][ <esc> cancel ]"
        );
        assert_eq!(
            footer_at(&mut app, 60),
            "[ <g> go to ][ <t> next view ][ <esc> cancel ]"
        );
        assert_eq!(footer_at(&mut app, 40), "[ <g> go to ][ <esc> cancel ]");
        assert_eq!(footer_at(&mut app, 26), "[ <g> ][ <esc> cancel ]");
    }

    #[test]
    fn the_panel_title_carries_its_count_and_filter_and_no_view_names() {
        let (_world, mut app) = pending_push();
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(lines[2].starts_with("┏ 2 changes ━━"), "{}", lines[2]);
        press(&mut app, "/zsh\n");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[2].starts_with("┏ 1/2 changes · /zsh ━━"),
            "{}",
            lines[2]
        );
        press(&mut app, "\x1bgt");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(lines[2].starts_with("┏ 1 mapping ━━"), "{}", lines[2]);
    }

    #[test]
    fn the_tab_row_counts_nothing_while_a_read_is_in_flight_or_has_failed() {
        let (_world, mut app) = pending_push();
        app.loading = true;
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences*][ mappings ][ config ]"
        );
        app.fail("mirror: Permission denied");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences*][ mappings ][ config ]"
        );
    }

    #[test]
    fn at_the_floor_the_tab_row_keeps_the_selected_view_whole_and_no_row_is_clipped() {
        let world = World::new();
        for at in 0..120 {
            world.write(&format!("local/file{at:03}"), "x");
        }
        let (_, mut app) = world.app("push");
        assert_eq!(
            tab_row(&mut app, 40),
            "[*differences*][ mappings ][ config ]"
        );
        press(&mut app, "gt");
        assert_eq!(
            tab_row(&mut app, 38),
            "[ differences ][*mappings*][ config ]"
        );
        assert_eq!(tab_row(&mut app, 36), "[ d ][*mappings*][ c ]");
        assert!(
            draw(&mut app, &Palette::plain(), 40, 12)
                .iter()
                .all(|line| width(line) <= 40)
        );
    }

    #[test]
    fn the_tab_row_is_drawn_in_the_full_view_and_over_a_failed_apply() {
        let (_world, mut app) = pending_push();
        press(&mut app, "\n");
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 2*][ mappings 1 ][ config ]"
        );
        app.mode = Mode::Done(Applied::default());
        assert_eq!(
            tab_row(&mut app, 100),
            "[*differences 2*][ mappings 1 ][ config ]"
        );
    }

    #[test]
    fn a_change_row_is_its_tick_its_mark_and_its_written_destination() {
        let (_world, mut app) = pending_push();
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("▌ [-] + $ROOT/mirror/zshrc"), "{text}");
        assert!(
            text.contains("  [-] ~ $ROOT/mirror/nvim/init.lua"),
            "{text}"
        );
        press(&mut app, " ");
        assert!(screen(&mut app, 100, 20).contains("[x] + $ROOT/mirror/zshrc"));
    }

    #[test]
    fn a_row_draws_its_tick_bare_where_the_mark_is_a_box_and_its_path_takes_the_cells() {
        let (_world, mut app) = pending_push();
        for form in [GlyphForm::Nerd, GlyphForm::Unicode] {
            let boxed = Palette::new(Depth::Plain, form, &Table::new());
            let off = tokens::GLYPH_CHECK_OFF.drawn(form);
            let lines = draw(&mut app, &boxed, 100, 20);
            let row = lines
                .iter()
                .find(|line| line.contains("$ROOT/mirror/zshrc"))
                .expect("the row is drawn");
            assert!(row.contains(&format!("▌ {off} ")), "{row}");
            assert!(!row.contains('[') && !row.contains(']'), "{row}");

            // The row is two cells shorter than its bracketed form, and at
            // its own width nothing of the path is cut.
            let first = &app.snapshot.changes.as_ref().unwrap()[0];
            let whole = change_row(first, false, 400, "", &boxed).width();
            let bracketed = change_row(first, false, 400, "", &Palette::plain()).width();
            assert_eq!(bracketed - whole, 2);
            let fitted = change_row(first, false, whole, "", &boxed).to_string();
            assert!(!fitted.contains('…'), "{fitted}");

            press(&mut app, "\n");
            let title = &draw(&mut app, &boxed, 100, 20)[2];
            assert!(
                title.contains(&format!(" {off} 1 of 2 · esc back ")),
                "{title}"
            );
            press(&mut app, "\x1b");
        }
    }

    #[test]
    fn the_pane_follows_the_cursor_with_the_files_content_difference() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j");
        let text = screen(&mut app, 100, 24);
        assert!(text.contains(" detail · d closes "), "{text}");
        assert!(text.contains("kind     ~ modified"), "{text}");
        assert!(text.contains("@@ -1 +1,2 @@"), "{text}");
        assert!(text.contains("+set wrap"), "{text}");
        assert!(text.contains("mapping  ROOT  local"), "{text}");
    }

    #[test]
    fn the_pane_sits_beside_the_list_on_a_wide_terminal_and_is_gone_on_a_short_one() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j");
        let wide = draw(&mut app, &Palette::plain(), 140, 20);
        assert!(wide[2].contains("2 changes") && wide[2].contains("detail · d closes"));
        let short = screen(&mut app, 80, 10);
        assert!(!short.contains("d closes"), "{short}");
        assert!(short.contains("2 changes"), "{short}");
    }

    #[test]
    fn the_detail_goes_beside_only_with_columns_to_spare_and_hugs_its_rows_there() {
        let (_world, mut app) = pending_push();
        let wide = draw(&mut app, &Palette::plain(), 140, 30);
        assert!(wide[2].contains("detail · d closes"), "{}", wide[2]);
        let closed = wide
            .iter()
            .position(|line| line.ends_with('┘'))
            .expect("the detail panel closes");
        assert!(closed < 12, "the detail does not hug its rows: {closed}");
        assert!(wide[28].starts_with('┗'), "{}", wide[28]);

        let narrow = draw(&mut app, &Palette::plain(), 70, 30);
        assert!(!narrow[2].contains("detail"), "{}", narrow[2]);
        assert!(narrow.iter().any(|line| line.starts_with("┌ detail")));
    }

    #[test]
    fn a_key_list_line_that_does_not_fit_ends_on_an_ellipsis_inside_the_body() {
        let (_world, mut app) = pending_push();
        press(&mut app, "?");
        let lines = draw(&mut app, &Palette::plain(), 40, 30);
        let cut = lines
            .iter()
            .find(|line| line.contains("apply ticked rows"))
            .expect("the apply key is listed");
        assert!(cut.contains("or…"), "{cut}");
        let top = lines
            .iter()
            .find(|line| line.contains("┏ keys"))
            .expect("the key list is drawn");
        assert!(!top.starts_with('┏'), "{top}");
    }

    #[test]
    fn a_long_diff_in_the_panel_shows_whole_hunks_and_counts_the_rest() {
        let world = World::new();
        let old: Vec<String> = (0..60).map(|n| format!("line {n}")).collect();
        let mut new = old.clone();
        new[2] = "changed early".into();
        new[50] = "changed late".into();
        world.write("mirror/long", &(old.join("\n") + "\n"));
        world.write("local/long", &(new.join("\n") + "\n"));
        let (_, mut app) = world.app("push");
        let text = screen(&mut app, 80, 22);
        assert!(text.contains("changed early"), "{text}");
        assert!(text.contains("+1 hunk · enter"), "{text}");
        assert!(!text.contains("changed late"), "{text}");
    }

    #[test]
    fn moving_the_cursor_onto_a_long_diff_never_moves_the_list() {
        let world = World::new();
        let deep = "a-folder-with-a-long-name/and-another-one-inside-it";
        for at in 0..12 {
            world.write(&format!("local/{deep}/added{at:02}"), "x");
        }
        let old: Vec<String> = (0..60).map(|n| format!("line {n}")).collect();
        let mut new = old.clone();
        for at in (0..60).step_by(8) {
            new[at] = format!("changed {at}");
        }
        world.write("mirror/long", &(old.join("\n") + "\n"));
        world.write("local/long", &(new.join("\n") + "\n"));
        let (_, mut app) = world.app("push");
        let list_ends = |lines: &[String]| {
            lines
                .iter()
                .position(|line| line.starts_with('┗'))
                .expect("the list closes")
        };

        for (cols, rows) in [(80, 30), (200, 40)] {
            press(&mut app, "gg");
            let on_short = draw(&mut app, &Palette::plain(), cols, rows);
            press(&mut app, "G");
            let on_long = draw(&mut app, &Palette::plain(), cols, rows);
            assert!(
                on_long.iter().any(|line| line.contains("changed 0")),
                "{on_long:#?}"
            );
            if cols == 80 {
                assert_eq!(list_ends(&on_short), list_ends(&on_long));
                assert!(list_ends(&on_long) > 12, "{on_long:#?}");
            } else {
                let edge = |lines: &[String]| {
                    let cells: Vec<char> = lines[3].chars().collect();
                    cells
                        .iter()
                        .rposition(|&c| c == '┃')
                        .expect("the list's right edge")
                };
                assert_eq!(edge(&on_short[..]), edge(&on_long[..]));
            }
        }
    }

    #[test]
    fn a_key_list_too_tall_for_the_body_counts_what_lies_below_and_names_no_key() {
        let (_world, mut app) = pending_push();
        press(&mut app, "?");
        let text = screen(&mut app, 100, 12);
        assert!(text.contains(" more"), "{text}");
        assert!(text.contains("… "), "{text}");
        assert!(!text.contains("scroll"), "{text}");
    }

    /// A push of `files` added files, which is that many rows.
    fn long_list(files: usize) -> (World, App) {
        let world = World::new();
        for at in 0..files {
            world.write(&format!("local/file{at:02}"), "x");
        }
        let (_, app) = world.app("push");
        (world, app)
    }

    /// The files the list shows, first to last, at 80 columns.
    fn files_shown(app: &mut App, rows: u16) -> Vec<String> {
        draw(app, &Palette::plain(), 80, rows)
            .iter()
            .filter(|line| line.starts_with('┃'))
            .filter_map(|line| line.split_whitespace().find(|word| word.contains("/file")))
            .map(|path| path.rsplit('/').next().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_list_longer_than_its_panel_spends_no_row_on_where_the_cursor_is() {
        let (_world, mut app) = long_list(30);
        press(&mut app, "jj");
        let lines = draw(&mut app, &Palette::plain(), 80, 11);
        assert!(lines[2].starts_with("┏ 30 changes "), "{}", lines[2]);
        assert!(lines[8].contains("file05"), "{}", lines[8]);
        assert!(lines[9].starts_with('┗'), "{}", lines[9]);
        assert!(!lines.join("\n").contains("row 3 of 30"), "{lines:#?}");
    }

    #[test]
    fn the_top_border_counts_the_rows_out_of_sight_and_says_nothing_when_all_fit() {
        let (_world, mut app) = long_list(30);
        let border = |app: &mut App, rows: u16| draw(app, &Palette::plain(), 80, rows)[2].clone();

        // Six rows in sight: nothing above the first, 24 below. The plain
        // palette draws the two marks in their ASCII form.
        let top = border(&mut app, 11);
        assert!(top.ends_with("━ 24 v ┓"), "{top}");
        press(&mut app, "G");
        let end = border(&mut app, 11);
        assert!(end.ends_with("━ ^ 24 ┓"), "{end}");
        for _ in 0..10 {
            press(&mut app, "k");
        }
        let middle = border(&mut app, 11);
        assert!(middle.ends_with("━ ^ 17 · 7 v ┓"), "{middle}");

        // A terminal tall enough for every row counts nothing.
        let whole = border(&mut app, 40);
        assert!(!whole.contains(" v ") && !whole.contains(" ^ "), "{whole}");
    }

    #[test]
    fn moving_inside_the_window_moves_the_cursor_and_the_list_stays_still() {
        let (_world, mut app) = long_list(30);
        press(&mut app, "G");
        let at_the_end = files_shown(&mut app, 15);
        assert_eq!(at_the_end.len(), 10);
        assert_eq!(at_the_end.last().map(String::as_str), Some("file29"));

        // Up through the window, as far as its margin: the same ten rows.
        for _ in 0..7 {
            press(&mut app, "k");
            assert_eq!(files_shown(&mut app, 15), at_the_end);
        }
        assert_eq!(app.cursor(), 22);
        // One more would leave fewer than two rows above the cursor.
        press(&mut app, "k");
        let moved = files_shown(&mut app, 15);
        assert_eq!(moved.first().map(String::as_str), Some("file19"));
        assert_eq!(moved.last().map(String::as_str), Some("file28"));
    }

    #[test]
    fn the_cursor_keeps_two_rows_of_context_while_rows_remain_that_way() {
        let (_world, mut app) = long_list(30);
        files_shown(&mut app, 15);
        // Ten rows in sight: the window is still until the cursor is three
        // from its last row, then moves a row with it.
        for (cursor, first) in [(7, "file00"), (8, "file01"), (9, "file02")] {
            while app.cursor() < cursor {
                press(&mut app, "j");
            }
            assert_eq!(files_shown(&mut app, 15)[0], first, "cursor on {cursor}");
        }
        // At the last rows no row is left blank that a row could fill.
        press(&mut app, "G");
        assert_eq!(files_shown(&mut app, 15)[0], "file20");
    }

    #[test]
    fn a_page_is_the_rows_in_view_and_half_of_one_is_half_of_them() {
        let page = KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE);
        let ctrl = |c: char| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        for (rows, in_view) in [(11, 6), (15, 10), (25, 20)] {
            let (_world, mut app) = long_list(60);
            assert_eq!(files_shown(&mut app, rows).len(), in_view);
            app.on_key(page);
            assert_eq!(app.cursor(), in_view, "pgdn at {rows} rows");
            files_shown(&mut app, rows);
            app.on_key(ctrl('f'));
            assert_eq!(app.cursor(), 2 * in_view, "ctrl+f at {rows} rows");
            app.on_key(ctrl('b'));
            assert_eq!(app.cursor(), in_view, "ctrl+b at {rows} rows");
            app.on_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
            assert_eq!(app.cursor(), 0, "pgup at {rows} rows");
            app.on_key(ctrl('d'));
            assert_eq!(app.cursor(), in_view / 2, "ctrl+d at {rows} rows");
            app.on_key(ctrl('u'));
            assert_eq!(app.cursor(), 0, "ctrl+u at {rows} rows");
        }
    }

    #[test]
    fn each_view_keeps_its_own_window_and_a_filter_starts_at_its_first_match() {
        let (_world, mut app) = long_list(30);
        press(&mut app, "G");
        assert_eq!(files_shown(&mut app, 15)[0], "file20");
        // Away to another view and back: the window is where it was.
        press(&mut app, "gtgT");
        assert_eq!(files_shown(&mut app, 15)[0], "file20");
        // A filter narrows the rows and the cursor goes to the first of them.
        press(&mut app, "/file1\n");
        let matched = files_shown(&mut app, 12);
        assert_eq!(matched[0], "file10");
        assert_eq!(app.cursor(), 0);
    }

    #[test]
    fn the_full_view_is_the_same_window_with_no_cursor_and_the_same_counts() {
        let world = World::new();
        let lines: Vec<String> = (0..80).map(|n| format!("line {n}")).collect();
        world.write("local/long", &lines.join("\n"));
        let (_, mut app) = world.app("push");
        press(&mut app, "\n");
        let top = draw(&mut app, &Palette::plain(), 100, 20);
        let in_view = top.iter().filter(|line| line.starts_with('┃')).count();
        assert!(
            top[2].contains(" v ") && !top[2].contains(" ^ "),
            "{}",
            top[2]
        );
        assert!(!top.join("\n").contains(" of 8"), "{top:#?}");
        let first = |lines: &[String]| -> String {
            lines
                .iter()
                .find_map(|line| line.split_once("+line "))
                .map(|(_, rest)| rest.split_whitespace().next().unwrap().to_string())
                .expect("a line of the file")
        };
        let from = first(&top).parse::<usize>().unwrap();

        // A page is the rows the view holds, and half of one is half of them.
        app.on_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        let paged = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            paged[2].contains(&format!(" ^ {in_view} · ")),
            "{}",
            paged[2]
        );
        app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        let half = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            half[2].contains(&format!(" ^ {} · ", in_view - in_view / 2)),
            "{}",
            half[2]
        );
        app.on_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        let back = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(first(&back).parse::<usize>().unwrap(), from);

        press(&mut app, "G");
        let end = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            end[2].contains(" ^ ") && !end[2].contains(" v "),
            "{}",
            end[2]
        );
        assert!(end.join("\n").contains("+line 79"), "{end:#?}");
    }

    #[test]
    fn describing_a_row_replaces_the_body_and_names_the_row_in_the_header() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j\n");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[0].contains("push  ›  $ROOT/mirror/nvim/init.lua"),
            "{}",
            lines[0]
        );
        assert!(
            lines[2].starts_with("┏ [-] 2 of 2 · esc back "),
            "{}",
            lines[2]
        );
        assert!(!lines.join("\n").contains("2 changes"));
        assert!(lines[19].contains("[ <esc> back ]"), "{}", lines[19]);
    }

    #[test]
    fn the_full_view_shows_whether_its_file_is_ticked() {
        let (_world, mut app) = pending_push();
        press(&mut app, "\n");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[2].starts_with("┏ [-] 1 of 2 · esc back "),
            "{}",
            lines[2]
        );
        press(&mut app, " K");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[2].starts_with("┏ [x] 1 of 2 · esc back "),
            "{}",
            lines[2]
        );
    }

    #[test]
    fn the_key_list_names_the_full_views_keys_and_its_tick_only_where_rows_tick() {
        let (_world, mut app) = pending_push();
        press(&mut app, "?");
        let changes = screen(&mut app, 100, 40);
        assert!(
            changes.contains("J/K        next, previous file"),
            "{changes}"
        );
        assert!(
            changes.contains("space      in the full view, tick it"),
            "{changes}"
        );
        press(&mut app, "\x1bgt?");
        let mappings = screen(&mut app, 100, 40);
        assert!(
            mappings.contains("J/K        next, previous file"),
            "{mappings}"
        );
        assert!(!mappings.contains("tick it"), "{mappings}");
    }

    #[test]
    fn a_view_with_no_rows_says_so_calmly_and_counts_zero() {
        let world = World::new();
        let (_, mut app) = world.app("push");
        let text = screen(&mut app, 80, 12);
        assert!(text.contains("0 changes"), "{text}");
        assert!(text.contains("Everything is in sync."), "{text}");
        assert!(!text.contains("couldn't"), "{text}");

        let (_, mut status) = world.app("status");
        assert!(screen(&mut status, 80, 12).contains("Everything is in sync."));
    }

    #[test]
    fn a_kept_filter_rides_in_the_title_with_matched_against_total() {
        let (_world, mut app) = pending_push();
        press(&mut app, "/zsh\n");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("1/2 changes · /zsh"), "{text}");
        press(&mut app, "/nothing-matches\n");
        assert!(screen(&mut app, 100, 20).contains("No rows match the filter."));
    }

    #[test]
    fn a_drift_row_spells_which_way_it_leans_and_why() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "y");
        let (_, mut app) = world.app("status");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(lines[0].ends_with("1 push · 1 pull"), "{}", lines[0]);
        assert!(
            text.contains("[-] push     $ROOT/local/mine  only on this machine"),
            "{text}"
        );
        assert!(
            text.contains("[-] pull     $ROOT/local/theirs  only in the mirror"),
            "{text}"
        );
        assert!(lines[19].contains("[ <p/l> send ]"), "{}", lines[19]);
    }

    #[test]
    fn a_confirmation_states_the_number_and_that_nothing_is_written_yet() {
        let (_world, mut app) = pending_push();
        press(&mut app, "A");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains("apply 2 files?"), "{text}");
        assert!(text.contains("push      2 files to the mirror"), "{text}");
        assert!(text.contains("nothing is written until y"), "{text}");
        assert!(lines[19].contains("any other key"), "{}", lines[19]);
    }

    #[test]
    fn an_apply_that_failed_lists_every_failed_write_and_hook_until_a_key() {
        use crate::cockpit::app::Failure;
        use crate::hook::Outcome;
        let (_world, mut app) = pending_push();
        app.mode = Mode::Done(Applied {
            asked: 3,
            written: 2,
            failures: vec![Failure {
                path: "~/.config/tmux/tmux.conf".into(),
                cause: "Permission denied: tmux.conf".into(),
                advice: Some("Try: chmod +w <path> or check file permissions"),
            }],
            hooks: vec![
                Outcome {
                    command: "luac -p init.lua".into(),
                    succeeded: false,
                    stderr: "unexpected symbol near '='".into(),
                },
                Outcome {
                    command: "chmod +x tm".into(),
                    succeeded: true,
                    stderr: String::new(),
                },
            ],
        });
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains("1 write · failed"), "{text}");
        assert!(text.contains("failed  ~/.config/tmux/tmux.conf"), "{text}");
        assert!(text.contains("Try: chmod +w"), "{text}");
        assert!(text.contains("2 hooks · 1 failed"), "{text}");
        assert!(text.contains("| unexpected symbol near '='"), "{text}");
        assert!(text.contains("ran     chmod +x tm"), "{text}");
        assert!(lines[19].contains("back to the list"), "{}", lines[19]);
    }

    #[test]
    fn a_confirmation_counts_the_files_going_each_way() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "y");
        let (_, mut app) = world.app("status");
        press(&mut app, "A");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains(" apply "), "{text}");
        assert!(text.contains("apply 2 files?"), "{text}");
        assert!(text.contains("pull      1 file to this machine"), "{text}");
        assert!(text.contains("push      1 file to the mirror"), "{text}");
    }

    #[test]
    fn the_key_list_names_the_views_own_keys_and_what_its_marks_mean() {
        let (_world, mut app) = pending_push();
        press(&mut app, "?");
        let lines = draw(&mut app, &Palette::plain(), 100, 30);
        let text = lines.join("\n");
        assert!(text.contains(" keys · ? closes "), "{text}");
        assert!(
            text.contains("r          keep the destination's version"),
            "{text}"
        );
        assert!(text.contains("d          detail panel"), "{text}");
        assert!(
            text.contains("~ modified    rewritten in place at the destination"),
            "{text}"
        );
        assert!(lines[29] == "[ <any key> close ]");

        let world = World::new();
        world.write("local/mine", "x");
        let (_, mut status) = world.app("status");
        press(&mut status, "?");
        let text = screen(&mut status, 100, 30);
        assert!(text.contains("p          send the row as a push"), "{text}");
        assert!(
            text.contains("pull       the mirror is ahead; a pull would carry it to the machine"),
            "{text}"
        );
    }

    #[test]
    fn a_long_detail_value_wraps_under_the_value_column_never_cut() {
        let world = World::new();
        world.write("local/mine", "x");
        let (_, mut app) = world.app("status");
        let lines = draw(&mut app, &Palette::plain(), 60, 24);
        let text = lines.join("\n");
        assert!(
            text.contains("│ lean     push — the machine is ahead; a push would       │"),
            "{text}"
        );
        assert!(
            text.contains("│          carry it to the mirror "),
            "{text}"
        );
    }

    #[test]
    fn d_closes_the_detail_panel_and_opens_it_again() {
        let (_world, mut app) = pending_push();
        assert!(screen(&mut app, 100, 24).contains("detail · d closes"));
        press(&mut app, "d");
        assert!(!screen(&mut app, 100, 24).contains("detail"));
        press(&mut app, "d");
        assert!(screen(&mut app, 100, 24).contains("detail · d closes"));
    }

    #[test]
    fn a_drift_rows_detail_says_what_its_lean_means_for_the_next_sync() {
        let world = World::new();
        world.write("local/mine", "x");
        let (_, mut app) = world.app("status");
        let text = screen(&mut app, 100, 24);
        assert!(
            text.contains(
                "lean     push — the machine is ahead; a push would carry it to the mirror"
            ),
            "{text}"
        );
        assert!(text.contains("why      only on this machine"), "{text}");
    }

    #[test]
    fn the_mappings_table_lifts_the_shared_root_into_a_scope_and_drops_a_repeated_destination() {
        let world = World::new();
        let mut session = world.session("status");
        for folder in ["local/nvim", "mirror/nvim", "local/zsh", "mirror/zsh-work"] {
            std::fs::create_dir_all(world.at(folder)).unwrap();
        }
        world.write(
            "dotsync.toml",
            "[[sync.xdg_config]]\npath = \"nvim\"\nforce = true\n[[sync.xdg_config]]\npath = \"zsh\"\nas = \"zsh-work\"\n[[sync.home]]\npath = \".missing\"\n",
        );
        let env = crate::paths::Env::fixed([
            ("HOME", world.at("home")),
            ("HOME_MIRROR", world.at("mirror")),
            ("XDG_CONFIG_HOME", world.at("local")),
            ("XDG_CONFIG_HOME_MIRROR", world.at("mirror")),
            ("XDG_STATE_HOME", world.at("state")),
        ]);
        session.config =
            crate::config::Config::load(&world.at("dotsync.toml"), Direction::Push, &env).unwrap();
        let mut app = App::new(session.snapshot(false).unwrap());
        press(&mut app, "gt");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("SCOPE   PATH"), "{text}");
        assert!(text.contains("!   config  nvim"), "{text}");
        assert!(text.contains("config  zsh       → zsh-work"), "{text}");
        assert!(text.contains("? home    .missing"), "{text}");
        assert!(text.contains("1 invalid"), "{text}");
    }

    #[test]
    fn at_the_floor_every_row_still_draws_whole_and_the_key_list_stays_in_the_footer() {
        let world = World::new();
        world.write("local/nvim/lua/plugins/telescope-extensions.lua", "x");
        let (_, mut app) = world.app("push");
        let lines = draw(&mut app, &Palette::plain(), 40, 12);
        assert!(lines[0].starts_with("dotsync  ›  push"), "{}", lines[0]);
        assert!(
            lines.join("\n").contains("…"),
            "a long path is cut in its middle"
        );
        assert_eq!(lines[11], "[ <?> help ][ <a> apply ][ <g> go to ]");
        assert!(lines.iter().all(|line| width(line) <= 40));
    }

    #[test]
    fn a_terminal_too_small_to_lay_out_is_clipped_never_a_panic() {
        let (_world, mut app) = pending_push();
        for (width, height) in [(24, 6), (10, 3), (3, 1), (1, 1)] {
            draw(&mut app, &Palette::plain(), width, height);
        }
        press(&mut app, "?");
        draw(&mut app, &Palette::plain(), 20, 5);
        press(&mut app, "\x1b\n");
        draw(&mut app, &Palette::plain(), 20, 5);
    }

    #[test]
    fn a_lasting_condition_is_one_warning_line_above_the_rows_it_qualifies() {
        let (_world, mut app) = pending_push();
        app.snapshot
            .caveats
            .push("the mirror is 3 commits behind origin/main — pull the repository first".into());
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[3].contains("! the mirror is 3 commits behind origin/main"),
            "{}",
            lines[3]
        );
        assert!(lines[4].contains("[-] +"), "{}", lines[4]);
    }

    #[test]
    fn a_terminal_too_short_for_both_keeps_the_tab_row_and_drops_the_caveats() {
        let (_world, mut app) = pending_push();
        app.snapshot
            .caveats
            .push("the mirror is 3 commits behind origin/main".into());
        let roomy = draw(&mut app, &Palette::plain(), 100, 11);
        assert_eq!(roomy[1], "[ differences 2 ][ mappings 1 ][ config ]");
        assert!(
            roomy[3].contains("! the mirror is 3 commits"),
            "{}",
            roomy[3]
        );
        let short = draw(&mut app, &Palette::plain(), 100, 10);
        assert_eq!(short[1], "[ differences 2 ][ mappings 1 ][ config ]");
        assert!(!short.join("\n").contains("the mirror is"), "{short:#?}");
        assert!(short[3].contains("[-] +"), "{}", short[3]);
    }

    #[test]
    fn a_change_is_painted_in_its_kinds_decision_and_the_selection_fills_its_row() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphForm::Ascii, &Table::new());
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let selected = &buffer[(8, 3)];
        let other = &buffer[(8, 4)];
        assert_eq!(selected.bg, cli_ui::Theme::accent_dim(&palette));
        assert_eq!(
            other.fg,
            ratatui::style::Color::Indexed(crate::ui::tokens::CHANGE_MODIFIED.indexed)
        );
    }

    #[test]
    fn a_missing_configuration_is_a_setup_screen_that_says_nothing_was_changed() {
        let error = ConfigError::new(
            ConfigErrorKind::Missing,
            "Config file not found: /home/u/.config/dotsync.toml\n\nTo create a default configuration file, run:\n  dotsync setup",
        );
        let mut terminal = Terminal::new(TestBackend::new(90, 20)).unwrap();
        terminal
            .draw(|frame| render_blocking_error(frame, &error, &Palette::plain()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("no configuration found"), "{text}");
        assert!(
            text.contains("looked at /home/u/.config/dotsync.toml"),
            "{text}"
        );
        assert!(text.contains("dotsync setup"), "{text}");
        assert!(text.contains("nothing was changed"), "{text}");
    }

    #[test]
    fn a_configuration_error_names_the_files_it_was_read_through() {
        let error = ConfigError::key("Unknown key 'x'")
            .through(&["/a/pointer.toml".to_string(), "/repo/real.toml".to_string()]);
        let shown = blocking(&error);
        assert_eq!(shown.headline, "couldn't read the configuration");
        assert_eq!(
            shown.detail,
            [
                "Unknown key 'x'",
                "read through: /a/pointer.toml → /repo/real.toml",
                "nothing was changed"
            ]
        );
    }

    #[test]
    fn a_list_behind_an_overlay_keeps_its_marker_and_weight_without_the_fill() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphForm::Ascii, &Table::new());
        press(&mut app, "?");
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(2, 3)].symbol(), "▌");
        let cell = &buffer[(5, 3)];
        assert_ne!(cell.bg, cli_ui::Theme::accent_dim(&palette));
        assert!(cell.modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn a_tables_header_is_uppercase_in_the_accent_and_bold() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphForm::Ascii, &Table::new());
        press(&mut app, "gt");
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let header: String = (1..40)
            .map(|x| buffer[(x, 3)].symbol().to_string())
            .collect();
        assert!(header.contains("SOURCE"), "{header}");
        let at = 1 + header.find("SOURCE").unwrap() as u16;
        assert!(buffer[(at, 3)].modifier.contains(Modifier::BOLD));
        assert_eq!(buffer[(at, 3)].fg, cli_ui::Theme::accent(&palette));
    }

    #[test]
    fn while_a_filter_is_typed_the_footer_names_the_two_ways_out() {
        let (_world, mut app) = pending_push();
        press(&mut app, "/z");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(lines[19], "[ <>> keep ][ <esc> clear ]");
        assert!(lines[2].contains("· /z▊"), "{}", lines[2]);
    }

    #[test]
    fn the_colour_depth_changes_colour_and_nothing_else() {
        let (_world, mut app) = pending_push();
        let frame_at = |app: &mut App, depth: Depth| {
            let palette = Palette::new(depth, GlyphForm::Ascii, &Table::new());
            let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
            terminal.draw(|frame| render(frame, app, &palette)).unwrap();
            terminal.backend().buffer().clone()
        };
        let plain = frame_at(&mut app, Depth::Plain);
        let indexed = frame_at(&mut app, Depth::Indexed);
        let exact = frame_at(&mut app, Depth::Exact);
        let mut painted = false;
        for (at, cell) in plain.content().iter().enumerate() {
            for other in [&indexed.content()[at], &exact.content()[at]] {
                assert_eq!(cell.symbol(), other.symbol(), "cell {at}");
                assert_eq!(cell.modifier, other.modifier, "cell {at}");
                painted |= cell.fg != other.fg;
            }
        }
        assert!(painted, "a depth that paints differs from plain in colour");
    }

    #[test]
    fn a_read_in_flight_says_loading_in_the_count_slot_and_shows_no_rows() {
        let (_world, mut app) = pending_push();
        app.loading = true;
        let text = screen(&mut app, 100, 20);
        assert!(text.contains(" differences · loading "), "{text}");
        assert!(text.contains("| loading."), "{text}");
        assert!(!text.contains("[-]"), "{text}");
    }

    #[test]
    fn the_loading_spinner_turns_with_the_tick_in_the_form_chosen() {
        let (_world, mut app) = pending_push();
        app.loading = true;
        for form in GlyphForm::ALL {
            let palette = Palette::new(Depth::Plain, form, &Table::new());
            let ellipsis = tokens::GLYPH_PUNCT_ELLIPSIS.drawn(form);
            let frames: Vec<char> = tokens::GLYPH_SPINNER.drawn(form).chars().collect();
            for tick in [0, 1] {
                app.tick = tick;
                let text = draw(&mut app, &palette, 100, 20).join("\n");
                let frame = format!("{} loading{ellipsis}", frames[tick]);
                assert!(text.contains(&frame), "{text}");
            }
        }
    }

    #[test]
    fn the_cockpit_opens_on_a_loading_list_before_its_first_read_returns() {
        let world = World::new();
        world.write("local/zshrc", "x");
        let session = world.session("status");
        let mut app = App::waiting(session.pending());
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains(" differences · loading "), "{text}");
        assert!(text.contains("| loading."), "{text}");
        assert!(!text.contains("zshrc"), "{text}");
        assert!(
            !lines[0].contains("in sync"),
            "no result is claimed: {}",
            lines[0]
        );
        let mut narrow = App::waiting(session.pending());
        let header = &draw(&mut narrow, &Palette::plain(), 40, 20)[0];
        assert!(!header.contains("in sync"), "{header}");
        assert!(lines[19].contains("[ <q> quit ]"), "{}", lines[19]);
    }

    #[test]
    fn a_row_whose_content_difference_has_not_arrived_says_loading_in_the_pane() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j");
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &Palette::plain()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("diff     loading"), "{text}");
        assert!(!text.contains("@@"), "drawing read no file: {text}");

        let arrived = screen(&mut app, 100, 20);
        assert!(arrived.contains("@@ -1 +1,2 @@"), "{arrived}");
        assert!(!arrived.contains("diff     loading"), "{arrived}");
    }

    #[test]
    fn a_read_that_failed_names_its_cause_and_its_retry_key_and_is_never_an_empty_list() {
        let (_world, mut app) = pending_push();
        app.fail("mirror/nvim: Permission denied");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains(" differences · x count unknown "), "{text}");
        assert!(text.contains("x couldn't read the two sides"), "{text}");
        assert!(text.contains("mirror/nvim: Permission denied"), "{text}");
        assert!(!text.contains("everything is in sync"), "{text}");
        assert!(!text.contains("changes · 0"), "{text}");
        assert!(lines[19].starts_with("[ <R> retry ]"), "{}", lines[19]);
    }

    #[test]
    fn an_outcome_in_the_count_slot_is_the_titles_meta_in_its_own_colour() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphForm::Ascii, &Table::new());
        app.fail("mirror: Permission denied");
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..40)
            .map(|x| buffer[(x, 2)].symbol().to_string())
            .collect();
        assert!(
            row.starts_with("┏ differences · x count unknown ━"),
            "{row}"
        );
        assert_eq!(buffer[(2, 2)].fg, cli_ui::Theme::accent(&palette));
        assert_eq!(buffer[(16, 2)].fg, cli_ui::Theme::error(&palette));
    }

    #[test]
    fn a_narrowing_footer_loses_whole_hints_by_rank_and_never_the_key_list() {
        let (_world, mut app) = pending_push();
        assert_eq!(
            [120, 100, 72, 40, 30, 14].map(|width| footer_at(&mut app, width)),
            [
                "[ <?> help ][ <j/k> move ][ <>> open ][ <_> tick ][ <a> apply ][ <g> go to ][ </> filter ][ <q> quit ]",
                "[ <?> help ][ <j/k> move ][ <>> open ][ <_> tick ][ <a> apply ][ <g> go to ][ </> filter ]",
                "[ <?> help ][ <_> tick ][ <a> apply ][ <g> go to ][ </> filter ]",
                "[ <?> help ][ <a> apply ][ <g> go to ]",
                "[ <?> help ][ <a> apply ]",
                "[ <?> help ]",
            ]
        );
    }

    #[test]
    fn a_full_view_too_narrow_for_its_path_drops_whole_steps_of_the_header_never_letters() {
        let world = World::new();
        world.write("local/telescope-extensions.lua", "x");
        let (_, mut app) = world.app("push");
        press(&mut app, "\n");
        let path = "$ROOT/mirror/telescope-extensions.lua";
        let header = |app: &mut App, width| draw(app, &Palette::plain(), width, 20)[0].clone();
        assert!(header(&mut app, 100).starts_with(&format!("dotsync  ›  push  ›  {path} ")));
        assert!(header(&mut app, 56).starts_with(&format!("dotsync  ›  {path} ")));
        assert!(header(&mut app, 40).starts_with("dotsync  ›  push "));
        assert!(header(&mut app, 40).ends_with("1 added"));
    }

    // Composition parity with the design pages. A page state and a frame
    // drawn at the same size are each reduced to an outline: the header,
    // the tab row's views, each panel with its title, what the panel holds in
    // order, and the footer's keys. Colour, spacing and the sample's own
    // words are not in it. The page grids under design/frames are vendored by
    // `make design`.

    fn outline(lines: &[String]) -> Vec<String> {
        let digits = |text: &str| -> String {
            let mut out = String::new();
            for c in text.chars() {
                if c.is_ascii_digit() {
                    if !out.ends_with('N') {
                        out.push('N');
                    }
                } else {
                    out.push(c);
                }
            }
            out
        };
        let drawn: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
        let mut out = Vec::new();
        let mut detail = false;
        let last = drawn.len().saturating_sub(1);
        for (at, line) in drawn.iter().enumerate() {
            let first = line.chars().next().unwrap_or(' ');
            if at == 0 {
                out.push("header".to_string());
            } else if matches!(first, '┌' | '┏') {
                let title: String = line
                    .chars()
                    .skip(1)
                    .collect::<String>()
                    .trim_end_matches(['─', '━', '┐', '┓', ' '])
                    .trim()
                    .to_string();
                // What rides at the far end of the top border counts the rows
                // out of sight, and how many rows a run has is not composition.
                let title = title
                    .split(['─', '━'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                detail = title.starts_with("detail");
                out.push(format!("panel {}", digits(&title)));
            } else if matches!(first, '└' | '┗') {
                out.push("end".to_string());
            } else if matches!(first, '│' | '┃') {
                let inner: String = line
                    .chars()
                    .skip(1)
                    .collect::<String>()
                    .trim_end_matches(['│', '┃', ' '])
                    .to_string();
                let indent = inner.len() - inner.trim_start().len();
                let text = inner.trim().trim_start_matches('▌').trim();
                let words: Vec<&str> = text.split_whitespace().collect();
                let caps = !words.is_empty()
                    && words
                        .iter()
                        .all(|w| w.chars().all(|c| c.is_ascii_uppercase()));
                let entry = if text.is_empty() {
                    continue;
                } else if detail {
                    if indent > 1 {
                        continue;
                    }
                    format!("label {}", words[0])
                } else if text.starts_with("row ") && text.contains(" of ") {
                    "position".to_string()
                } else if caps {
                    format!("caps {}", words.join(" "))
                } else {
                    "rows".to_string()
                };
                if out.last() != Some(&entry) || entry != "rows" {
                    out.push(entry);
                }
            } else if at == 1 {
                let views: Vec<&str> = ribbons(line)
                    .into_iter()
                    .filter_map(|view| view.split_whitespace().next())
                    .collect();
                out.push(format!("tabs {}", views.join(" ")));
            } else if at == last {
                let keys: Vec<&str> = ribbons(line)
                    .into_iter()
                    .filter_map(|hint| hint.strip_prefix('<')?.rsplit_once("> "))
                    .map(|(key, _)| key_word(key))
                    .collect();
                out.push(format!("footer {}", keys.join(" ")));
            }
        }
        out
    }

    /// What each ribbon of a row says, whichever glyph form drew its two ends.
    fn ribbons(line: &str) -> Vec<&str> {
        let ends = [tokens::GLYPH_RIBBON_OPEN, tokens::GLYPH_RIBBON_CLOSE]
            .map(|glyph| [glyph.nerd, glyph.unicode, glyph.ascii]);
        line.split(|c: char| ends.as_flattened().contains(&c.to_string().as_str()))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .collect()
    }

    /// The word for a key cap, whichever glyph form drew it: a page draws its
    /// caps in one form and the frame in another. A page's grid holds one
    /// replacement character for a glyph outside the basic plane, so the drawn
    /// caps compare as one word, by their place in the row.
    fn key_word(cap: &str) -> &str {
        let drawn = |glyph: Glyph| [glyph.nerd, glyph.unicode, glyph.ascii].contains(&cap);
        let named = drawn(tokens::GLYPH_KEY_ENTER) || drawn(tokens::GLYPH_KEY_SPACE);
        if named || cap == "\u{fffd}" {
            "drawn"
        } else {
            cap
        }
    }

    /// The page's grid and the size it was drawn at.
    fn page(grid: &str) -> (Vec<String>, u16, u16) {
        let lines: Vec<String> = grid.lines().map(str::to_string).collect();
        let cols = lines[2].chars().count() as u16;
        (lines.clone(), cols, lines.len() as u16)
    }

    /// Every entry of `ours` of this kind is in the page's, in the page's
    /// order: a fixture need not fill every section the sample does.
    fn in_order(ours: &[String], theirs: &[String], kind: &str) -> bool {
        let mut rest = theirs.iter().filter(|e| e.starts_with(kind));
        ours.iter()
            .filter(|e| e.starts_with(kind))
            .all(|e| rest.any(|t| t == e))
    }

    fn regions(outline: &[String]) -> Vec<String> {
        let mut kept: Vec<String> = outline
            .iter()
            .filter(|e| !e.starts_with("label ") && !e.starts_with("caps "))
            .cloned()
            .collect();
        kept.dedup_by(|a, b| a == "rows" && b == "rows");
        kept
    }

    fn assert_composed_as_the_page(app: &mut App, grid: &str) {
        assert_composed(app, grid, &[], &[]);
    }

    /// `allowed` are entries the page's rules draw that its sample row has
    /// nothing to show for. `superseded` are entries the page still draws
    /// that a decision record has since replaced; each names its record where
    /// it is passed, and goes when the page is redrawn.
    fn assert_composed(app: &mut App, grid: &str, allowed: &[&str], superseded: &[&str]) {
        let (theirs, cols, rows) = page(grid);
        let ours: Vec<String> = outline(&draw(app, &Palette::plain(), cols, rows))
            .into_iter()
            .filter(|entry| !allowed.contains(&entry.as_str()))
            .collect();
        let theirs: Vec<String> = outline(&theirs)
            .into_iter()
            .filter(|entry| !superseded.contains(&entry.as_str()))
            .collect();
        assert_eq!(
            regions(&ours),
            regions(&theirs),
            "\nours: {ours:#?}\npage: {theirs:#?}"
        );
        for kind in ["label ", "caps "] {
            assert!(
                in_order(&ours, &theirs, kind),
                "\nours: {ours:#?}\npage: {theirs:#?}"
            );
        }
        assert!(
            ours.iter().any(|e| e.starts_with("label "))
                == theirs.iter().any(|e| e.starts_with("label "))
        );
    }

    #[test]
    fn the_changes_view_has_the_regions_nesting_and_row_order_of_its_page_state() {
        let world = World::new();
        let deep = "a-folder-with-a-long-name/and-another-one-inside-it";
        // As many changes as the page's sample, so the list fits as it does there.
        for at in 0..8 {
            world.write(&format!("local/{deep}/added{at:02}"), "x");
        }
        let old: Vec<String> = (0..200).map(|n| format!("line {n}")).collect();
        let mut new = old.clone();
        for at in [3, 60, 120, 180] {
            new[at] = format!("changed {at}");
        }
        world.write("mirror/long", &(old.join("\n") + "\n"));
        world.write("local/long", &(new.join("\n") + "\n"));
        let (_, mut app) = world.app("push");
        press(&mut app, "G");
        assert_composed_as_the_page(&mut app, include_str!("../../design/frames/changes.txt"));
    }

    #[test]
    fn the_drift_view_has_the_regions_nesting_and_row_order_of_its_page_state() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "y");
        world.write("local/both", "a");
        world.write("mirror/both", "b");
        let (_, mut app) = world.app("status");
        // The page's sample row has no content to compare; a row that has
        // one ends its detail on the diff.
        let grid = include_str!("../../design/frames/drift.txt");
        assert_composed(&mut app, grid, &["label diff"], &[]);
    }

    #[test]
    fn the_mappings_view_has_the_regions_nesting_and_row_order_of_its_page_state() {
        let world = World::new();
        world.write("local/init.lua", "x");
        let deep = "a-folder-with-a-long-name/and-another-one-inside-it/and-a-third";
        world.write(&format!("local-{deep}/f"), "x");
        world.write(&format!("mirror-{deep}/f"), "y");
        // As many mappings as the page's sample, so the list outgrows its panel as it does there.
        let mut more = String::new();
        for n in 0..26 {
            world.write(&format!("mirror{n:02}/f"), "x");
            std::fs::create_dir_all(world.at(&format!("local{n:02}"))).unwrap();
            more.push_str(&format!(
                "\n[[sync.mappings]]\nlocal = \"$ROOT/local{n:02}\"\nremote = \"$ROOT/mirror{n:02}\"\n"
            ));
        }
        let session = world.configured(
            "pull",
            &format!(
                "force = true\nignore = [\"lazy-lock.json\"]\nhooks = {{ post_pull = \"true\" }}\n\n\
                 [[sync.mappings]]\nlocal = \"$ROOT/local-{deep}\"\nremote = \"$ROOT/mirror-{deep}\"\n{more}"
            ),
        );
        let mut app = App::new(session.snapshot(false).unwrap());
        press(&mut app, "gt");
        // The page's list still ends on the row saying where the cursor is,
        // which ADR 0020 replaced with the counts on the top border.
        let grid = include_str!("../../design/frames/mappings.txt");
        assert_composed(&mut app, grid, &[], &["position"]);
        let ours = draw(&mut app, &Palette::plain(), 103, 43);
        assert!(ours[2].ends_with(" v ┓"), "{}", ours[2]);
    }

    #[test]
    fn the_config_view_has_the_regions_nesting_and_row_order_of_its_page_state() {
        let world = World::new();
        world.write("local/init.lua", "x");
        world.write("mirror/init.lua", "y");
        crate::repo::tests::run(&world.at("mirror"), &["init", "-q", "-b", "main"]);
        let mut more = String::new();
        for n in 0..4 {
            world.write(&format!("mirror{n:02}/f"), "x");
            std::fs::create_dir_all(world.at(&format!("local{n:02}"))).unwrap();
            more.push_str(&format!(
                "\n[[sync.mappings]]\nlocal = \"$ROOT/local{n:02}\"\nremote = \"$ROOT/mirror{n:02}\"\n\
                 hooks = {{ post_pull = \"true\" }}\n"
            ));
        }
        let session = world.configured("pull", &more);
        let mut app = App::new(session.snapshot(false).unwrap());
        press(&mut app, "gtgt");
        assert_composed_as_the_page(&mut app, include_str!("../../design/frames/config.txt"));
    }

    #[test]
    fn the_composition_check_ignores_colour_padding_and_the_glyph_form() {
        let tight = vec![
            "dotsync  ›  pull".to_string(),
            "\u{e0d7} differences 2 \u{e0b0}\u{e0d7} mappings 1 \u{e0b0}".to_string(),
            "┌ 2 changes ─┐".to_string(),
            "│▌ [ ] + a│".to_string(),
            "└──┘".to_string(),
            "\u{e0d7} <?> help \u{e0b0}\u{e0d7} <⎵> tick \u{e0b0}".to_string(),
        ];
        let loose = vec![
            "dotsync  ›  push        1 added".to_string(),
            "[ differences 14 ][ mappings ]".to_string(),
            "┏ 14 changes ━━━━━━━┓".to_string(),
            "┃ ▌ [ ] ~ b            ┃".to_string(),
            "┃   [ ] ~ c            ┃".to_string(),
            "┗━━━━━━━━━┛".to_string(),
            "[ <?> help ][ <_> tick ]".to_string(),
        ];
        assert_eq!(outline(&tight), outline(&loose));
    }
}
