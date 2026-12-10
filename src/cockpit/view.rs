//! How the cockpit is drawn: a pure function of the app's state and the
//! terminal's size, recomputed each frame. Every colour comes from the
//! palette and every shared shape from `cli_ui`; the layout is the design
//! system's, one header row, a body of bordered panels and one footer row.

use cli_ui::blocking::render_blocking;
use cli_ui::panel::render_panel_state;
use cli_ui::search::{highlight, search_hints, title_with_query};
use cli_ui::{
    Blocking, Chrome, Focus, Hint, PanelState, Recovery, Styles, bordered, footer_slots, pill,
    render_chrome, truncate,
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
    Flags, caveat, change_count, change_mark, diff_line, flag_gutter, lean_word, path_cell, tick,
    truncate_middle, width,
};
use crate::ui::{MIN_WIDTH, Palette};

use super::MappingView;
use super::app::{App, ConfigLine, Mode, Selected, Tab};

/// The widest a pane beside the list grows, and the body width that affords
/// one beside a list still wide enough to read.
const PANE_BESIDE_FROM: u16 = 110;
/// The body height from which a pane fits under the list.
const PANE_BELOW_FROM: u16 = 16;
/// The cells the label column of a row's detail takes.
const LABEL: usize = 10;

/// The one container: the shared bordered region with the one cell of
/// horizontal inset every panel keeps, so its inner width is its own less 4.
fn panel(title: impl Into<String>, focus: Focus, palette: &Palette) -> Block<'static> {
    bordered(title, focus, palette).padding(Padding::horizontal(1))
}

pub fn render(frame: &mut Frame, app: &mut App, palette: &Palette) {
    let area = frame.area();
    let described = selected_name(app);
    let title = match (&app.mode, &described) {
        (Mode::Describe { .. }, Some(name)) => {
            format!("{}  ›  {}", app.snapshot.command, truncate(name, 40))
        }
        _ => app.snapshot.command.clone(),
    };
    let trailing = header_counts(app, palette);
    let trailing_width: usize = trailing.iter().map(Span::width).sum::<usize>() + 1;
    let fixed = "dotsync".len() + 5 + width(&title) + 4 + trailing_width;
    let context = (fixed + width(&app.snapshot.config_path) <= area.width as usize)
        .then(|| app.snapshot.config_path.clone());
    let hints = if app.search.active {
        search_hints(palette)
    } else {
        footer_slots(&app.hints(), area.width as usize, palette)
    };

    let body = render_chrome(
        frame,
        area,
        Chrome {
            brand: "dotsync",
            title: &title,
            context: context.as_deref(),
            trailing: (fixed <= area.width as usize + 4).then_some(trailing),
            notification: app.notification.as_ref(),
            hints,
        },
        palette,
    );
    if body.height == 0 || body.width == 0 {
        return;
    }

    if matches!(app.mode, Mode::Describe { .. }) {
        let lines = detail(app, palette, body.width.saturating_sub(4) as usize);
        render_describe(
            frame,
            body,
            app,
            described.unwrap_or_default(),
            lines,
            palette,
        );
        return;
    }
    let pane = app.preview && described.is_some() && !app.loading && app.failure.is_none();
    let (list_area, pane_area) = split(body, pane, list_height(app));
    render_list(frame, list_area, app, palette);
    if let Some(pane_area) = pane_area {
        let block = panel(pane_title(app), Focus::Idle, palette);
        let inner = block.inner(pane_area);
        frame.render_widget(block, pane_area);
        let lines = detail(app, palette, inner.width as usize);
        let shown: Vec<Line> = lines.into_iter().take(inner.height as usize).collect();
        frame.render_widget(Paragraph::new(shown), inner);
    }
    match &app.mode {
        Mode::Keys => render_keys(frame, body, app, palette),
        Mode::Confirm { requests, sentence } => {
            let backs_up = requests.iter().any(|r| r.direction == Direction::Pull);
            render_confirm(frame, body, sentence, backs_up, palette);
        }
        _ => {}
    }
}

/// The rows the list would take if it could hug them: its records, its
/// caveats, a column header and its two borders.
fn list_height(app: &App) -> u16 {
    let header = u16::from(app.current() == Tab::Mappings);
    (app.visible().len() + shown_caveats(app).len()) as u16 + header + 2
}

fn split(body: Rect, pane: bool, wanted: u16) -> (Rect, Option<Rect>) {
    if !pane {
        return (body, None);
    }
    if body.width >= PANE_BESIDE_FROM {
        let pane_width = body.width * 45 / 100;
        let list = Rect {
            width: body.width - pane_width,
            ..body
        };
        let beside = Rect {
            x: body.x + list.width,
            width: pane_width,
            ..body
        };
        return (list, Some(beside));
    }
    if body.height >= PANE_BELOW_FROM {
        let list_height = wanted.clamp(6, body.height / 2);
        let list = Rect {
            height: list_height,
            ..body
        };
        let below = Rect {
            y: body.y + list_height,
            height: body.height - list_height,
            ..body
        };
        return (list, Some(below));
    }
    (body, None)
}

/// The counts that stand in the header on every view: how much would change
/// by kind, or which way the two sides lean, and how many mappings are broken.
fn header_counts(app: &App, palette: &Palette) -> Vec<Span<'static>> {
    let snapshot = &app.snapshot;
    let mut spans = Vec::new();
    if let Some(drift) = &snapshot.drift {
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
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!("{} invalid", snapshot.invalid_count()),
            palette.invalid(),
        ));
    }
    spans
}

/// The panel's meta: the views as peers, the one shown in capitals. It
/// follows the title on the border row, in secondary text, and gives way
/// whole when the row cannot hold it.
fn draw_meta(frame: &mut Frame, area: Rect, title: &str, app: &App, palette: &Palette) {
    draw_title_meta(frame, area, title, &views_meta(app), palette.muted());
}

/// The views as peers, the one shown in capitals.
fn views_meta(app: &App) -> String {
    let words: Vec<String> = app
        .tabs
        .iter()
        .enumerate()
        .map(|(at, tab)| {
            if at == app.tab {
                tab.word().to_uppercase()
            } else {
                tab.word().to_string()
            }
        })
        .collect();
    words.join(" · ")
}

/// What follows a panel's name on its title row, after the separator.
fn draw_title_meta(frame: &mut Frame, area: Rect, title: &str, meta: &str, style: Style) {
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

fn shown_caveats(app: &App) -> Vec<String> {
    if app.tab == 0 {
        app.snapshot.caveats.iter().take(3).cloned().collect()
    } else {
        Vec::new()
    }
}

fn empty_hint(app: &App) -> String {
    if !app.search.is_empty() {
        return "no rows match the filter".to_string();
    }
    match app.current() {
        Tab::Drift => "machine and mirror agree".to_string(),
        Tab::Changes => "everything is in sync".to_string(),
        Tab::Mappings => "no mappings configured for this direction".to_string(),
        Tab::Config => "nothing to show".to_string(),
    }
}

fn render_list(frame: &mut Frame, area: Rect, app: &App, palette: &Palette) {
    let visible = app.visible();
    let shown = app.visible_count();
    let count = if app.search.is_empty() {
        shown.to_string()
    } else {
        format!("{shown}/{}", app.total())
    };
    let base = format!("{} · {count}", app.current().word());
    let overlaid = !matches!(app.mode, Mode::List);
    let focus = if overlaid { Focus::Idle } else { Focus::Held };
    let title = title_with_query(&base, &app.search);
    let mut block = panel(title.clone(), focus, palette);

    // The count slot never lies: a read in flight and a read that failed
    // have counted nothing, so neither shows a number or the rows of the
    // read before.
    let outcome = if app.loading {
        Some(("loading".to_string(), palette.muted(), PanelState::Loading))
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
        // The name alone is the title; the outcome is its meta, which never
        // gives way to the views.
        let name = app.current().word();
        render_panel_state(frame, area, panel(name, focus, palette), &state, palette);
        draw_title_meta(frame, area, name, &slot, style);
        return;
    }

    let caveats = shown_caveats(app);
    if visible.is_empty() && caveats.is_empty() {
        let state = PanelState::Empty {
            hint: Some(empty_hint(app)),
        };
        render_panel_state(frame, area, block, &state, palette);
        draw_meta(frame, area, &title, app, palette);
        return;
    }

    let inner = block.inner(area);
    let cursor = app.cursor();
    if visible.len() > inner.height as usize && !visible.is_empty() {
        block = block.title_bottom(
            Line::from(Span::styled(
                format!(" row {} of {} ", cursor + 1, visible.len()),
                palette.muted(),
            ))
            .alignment(Alignment::Right),
        );
    }
    frame.render_widget(block, area);
    draw_meta(frame, area, &title, app, palette);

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
                    &truncate(text, inner.width.saturating_sub(2) as usize),
                    palette,
                )
            })
            .collect(),
        frame,
    );

    let row_width = inner.width.saturating_sub(2) as usize;
    let query = app.search.query.as_str();
    let layout = MappingsLayout::of(app, &visible, row_width, palette);
    if app.current() == Tab::Mappings && !visible.is_empty() {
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
            ConfigLine::Heading(_) => 0,
        })
        .max()
        .unwrap_or(0)
        .min(row_width / 2);
    let items: Vec<ListItem> = visible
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
    state.select(Some(cursor));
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
    let mark = change_mark(row.change.kind, palette);
    let tag = if row.orphan { " (orphan)" } else { "" };
    let lead = 4 + mark.width() + 1;
    let room = max.saturating_sub(lead + tag.len());
    let mut spans = vec![tick(ticked, palette), Span::raw(" "), mark, Span::raw(" ")];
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
    let lead = 4 + 8 + 1;
    let room = max.saturating_sub(lead);
    let path_width = width(&row.display).min(room);
    let mut spans = vec![
        tick(ticked, palette),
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
        ConfigLine::Heading(heading) => Line::from(Span::styled(
            *heading,
            palette.muted().add_modifier(Modifier::BOLD),
        )),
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

/// The mappings table solved at a width: which fields it shows and how wide.
/// Fields give way whole, in a fixed order, before a path is cut.
struct MappingsLayout {
    shown: Flags,
    gutter: bool,
    scope: usize,
    path: usize,
    dest: usize,
    counts: usize,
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
        if dest > 0 && path + 2 + dest <= room {
            layout.path = path + 2;
            layout.dest = dest;
        } else if dest > 0 && room >= 40 {
            layout.path = (room / 2).min(path + 2);
            layout.dest = room - layout.path;
        } else {
            layout.path = room.min(path + 2);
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
        let mut text = format!("  {:<gutter$}", "");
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
        Line::from(Span::styled(
            text,
            palette.muted().add_modifier(Modifier::BOLD),
        ))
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
            let label = truncate(&row.scope.label, self.scope.saturating_sub(2));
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

fn pane_title(app: &mut App) -> String {
    match app.diff() {
        Some((diff, title)) if diff.added + diff.removed > 0 => {
            format!("{title} · +{} -{}", diff.added, diff.removed)
        }
        Some((_, title)) => title,
        None => "mapping".to_string(),
    }
}

fn fact(key: &str, value: impl Into<String>, style: Style, palette: &Palette) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{key:<LABEL$}"),
            palette.muted().add_modifier(Modifier::BOLD),
        ),
        Span::styled(value.into(), style),
    ])
}

fn selected_name(app: &App) -> Option<String> {
    match app.selected() {
        Selected::None => None,
        Selected::Mapping(mapping) => Some(mapping.label()),
        Selected::Change(row) => Some(row.change.display.clone()),
        Selected::Drift(row) => Some(row.display.clone()),
    }
}

/// Everything known about the selected row: where it comes from, why it is
/// there, and for a file, what would change inside it. A path is cut in its
/// middle to `max` cells, the home directory written `~`.
fn detail(app: &mut App, palette: &Palette, max: usize) -> Vec<Line<'static>> {
    let plain = Style::default();
    let room = max.saturating_sub(LABEL);
    let path = |app: &App, path: &str| truncate_middle(&app.snapshot.short(path), room);
    let mut lines = match app.selected() {
        Selected::None => return Vec::new(),
        Selected::Mapping(mapping) => {
            let mut lines = vec![
                fact("src", path(app, &mapping.real_src), plain, palette),
                fact("dest", path(app, &mapping.real_dest), plain, palette),
            ];
            if let Some((reason, fix)) = &mapping.invalid {
                lines.push(fact(
                    "invalid",
                    format!("{reason} · fix: {fix}"),
                    palette.invalid(),
                    palette,
                ));
            }
            if mapping.flags.force {
                lines.push(fact(
                    "force",
                    "the destination is overwritten from the source",
                    palette.force(),
                    palette,
                ));
            }
            if !mapping.only.is_empty() {
                lines.push(fact("only", mapping.only.join(", "), plain, palette));
            }
            if !mapping.ignore.is_empty() {
                lines.push(fact("ignore", mapping.ignore.join(", "), plain, palette));
            }
            for hook in &mapping.hooks {
                lines.push(fact("hook", hook.clone(), plain, palette));
            }
            if app.snapshot.changes.is_some() {
                let mut spans = vec![Span::styled(
                    format!("{:<LABEL$}", "changes"),
                    palette.muted().add_modifier(Modifier::BOLD),
                )];
                spans.extend(change_count(
                    mapping.added,
                    mapping.modified,
                    mapping.removed,
                    palette,
                ));
                lines.push(Line::from(spans));
            }
            return lines;
        }
        Selected::Change(row) => {
            let kind = if row.orphan {
                "removed — placed by an earlier pull, no longer matched".to_string()
            } else {
                row.change.kind.word().to_string()
            };
            let mut lines = vec![fact(
                "change",
                kind,
                palette.change(row.change.kind),
                palette,
            )];
            if row.change.kind != Kind::Removed {
                lines.push(fact("from", path(app, &row.change.src), plain, palette));
            }
            lines.push(fact("to", path(app, &row.change.dest), plain, palette));
            if let Some(owner) = app.snapshot.owner(row) {
                lines.push(fact(
                    "mapping",
                    truncate_middle(&owner.label(), room),
                    plain,
                    palette,
                ));
            }
            lines
        }
        Selected::Drift(row) => vec![
            fact(
                "leans",
                format!("{} — {}", row.lean.word(), row.reason),
                palette.lean(row.lean),
                palette,
            ),
            fact("machine", path(app, &row.local), plain, palette),
            fact("mirror", path(app, &row.remote), plain, palette),
        ],
    };
    if let Some((diff, _)) = app.diff() {
        lines.push(Line::raw(""));
        lines.extend(diff.lines.iter().map(|line| diff_line(line, palette)));
    }
    lines
}

fn render_describe(
    frame: &mut Frame,
    body: Rect,
    app: &mut App,
    name: String,
    lines: Vec<Line<'static>>,
    palette: &Palette,
) {
    let position = format!(" {} of {} ", app.cursor() + 1, app.visible().len());
    let title = match app.diff() {
        Some((diff, title)) if diff.added + diff.removed > 0 => {
            format!("{title} · +{} -{}", diff.added, diff.removed)
        }
        Some((_, title)) => title,
        None => truncate(&name, body.width.saturating_sub(20) as usize),
    };
    let mut block = panel(title, Focus::Held, palette)
        .title_top(Line::from(Span::styled(position, palette.muted())).alignment(Alignment::Right));
    let inner = block.inner(body);
    let height = inner.height as usize;
    app.clamp_scroll(lines.len(), height);
    let Mode::Describe { scroll } = app.mode else {
        return;
    };
    if lines.len() > height {
        block = block.title_bottom(
            Line::from(Span::styled(
                format!(
                    " line {}–{} of {} ",
                    scroll + 1,
                    (scroll + height).min(lines.len()),
                    lines.len()
                ),
                palette.muted(),
            ))
            .alignment(Alignment::Right),
        );
    }
    frame.render_widget(block, body);
    let shown: Vec<Line> = lines.into_iter().skip(scroll).take(height).collect();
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
    sentence: &str,
    backs_up: bool,
    palette: &Palette,
) {
    let mut lines = vec![Line::styled(
        format!("{sentence}?"),
        Style::default().add_modifier(Modifier::BOLD),
    )];
    if backs_up {
        lines.push(Line::styled(
            "what a pull overwrites is backed up first",
            palette.muted(),
        ));
    }
    lines.push(Line::styled("nothing is written until y", palette.muted()));
    let widest = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let area = overlay(body, (widest + 6).max(MIN_WIDTH), lines.len() as u16 + 2);
    let block = panel("confirm", Focus::Held, palette);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_keys(frame: &mut Frame, body: Rect, app: &App, palette: &Palette) {
    let heading =
        |text: &'static str| Line::styled(text, palette.muted().add_modifier(Modifier::BOLD));
    let key = |keys: &'static str, does: &'static str| {
        let cap = pill(keys, cli_ui::Theme::accent(palette), palette);
        let gap = " ".repeat(11usize.saturating_sub(cap.width()));
        Line::from(vec![Span::raw(" "), cap, Span::raw(format!("{gap}{does}"))])
    };
    let mut lines = vec![
        heading("MOVE"),
        key("j/k", "down and up"),
        key("gg G", "first and last row"),
        key("tab 1-4", "next view, or a view by its place"),
        key("/", "filter the view; enter keeps, esc clears"),
        heading("ROW"),
        key("enter d", "the row's detail and content diff"),
        key("v", "show or hide the pane beside the list"),
        key("space", "tick the row for the next apply"),
    ];
    match app.current() {
        Tab::Drift => lines.extend([
            key("a A", "sync ticked rows, or all, the way each leans"),
            key("p", "push: this machine's version to the mirror"),
            key("l", "pull: the mirror's version onto this machine"),
        ]),
        Tab::Changes => lines.extend([
            key("a A", "apply ticked rows, or all of them"),
            key("r", "reverse: keep the destination's version"),
        ]),
        _ => {}
    }
    lines.extend([
        heading("APP"),
        key("R", "read everything again"),
        key("f", "fetch the mirror's remote, then read again"),
        key("?", "this list"),
        key("q", "quit"),
        heading("MARKS"),
    ]);
    let icons = &palette.icons;
    let mark = |icon: &str, style: Style, means: &'static str| {
        Line::from(vec![
            Span::styled(format!("  {:<11}", icon.trim_end()), style),
            Span::raw(means),
        ])
    };
    lines.extend([
        mark(
            &icons.created,
            palette.change(Kind::Added),
            "added: a file the run creates",
        ),
        mark(
            &icons.updated,
            palette.change(Kind::Modified),
            "modified: rewritten in place",
        ),
        mark(
            &icons.removed,
            palette.change(Kind::Removed),
            "removed: deleted at the destination",
        ),
        mark(
            &icons.force,
            palette.force(),
            "force: the source replaces the destination",
        ),
        mark(
            &icons.only,
            palette.muted(),
            "only: narrowed to a whitelist",
        ),
        mark(
            &icons.ignore,
            palette.muted(),
            "ignore: excludes a blacklist",
        ),
        mark(
            &icons.hook,
            palette.muted(),
            "hooks: commands run after a change",
        ),
        mark(
            &icons.invalid,
            palette.invalid(),
            "invalid: skipped this run",
        ),
    ]);
    let area = overlay(body, 64, lines.len() as u16 + 2);
    let block = panel("keys", Focus::Held, palette);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let shown: Vec<Line> = lines.into_iter().take(inner.height as usize).collect();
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
    if error.chain.len() > 1 {
        detail.push(format!("read through: {}", error.chain.join(" → ")));
    }
    detail.push("nothing was changed".to_string());
    Blocking {
        title: "dotsync".to_string(),
        headline: if missing {
            "no configuration yet".to_string()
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
            notification: None,
            hints: footer_slots(
                &[Hint::fixed("q", "quit")],
                frame.area().width as usize,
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
    use crate::cockpit::app::tests::{World, press};
    use crate::ui::{Depth, GlyphSet};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use toml::Table;

    fn draw(app: &mut App, palette: &Palette, width: u16, height: u16) -> Vec<String> {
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

    #[test]
    fn the_frame_is_one_header_row_a_bordered_body_and_one_footer_row() {
        let (_world, mut app) = pending_push();
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(lines[0].starts_with("dotsync  ›  push"), "{}", lines[0]);
        assert!(lines[0].ends_with("+1 ~1"), "{}", lines[0]);
        assert!(lines[1].starts_with('┏'), "{}", lines[1]);
        assert!(lines[19].starts_with("  j/k   move    "), "{}", lines[19]);
        assert!(lines[19].contains("   ?    keys"), "{}", lines[19]);
    }

    #[test]
    fn the_panel_title_counts_its_rows_and_names_the_views_with_the_shown_one_in_capitals() {
        let (_world, mut app) = pending_push();
        let text = screen(&mut app, 100, 20);
        assert!(text.contains(" changes · 2 "), "{text}");
        assert!(
            text.contains(" changes · 2 · CHANGES · mappings · config "),
            "{text}"
        );
        press(&mut app, "\t");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains(" mappings · 1 "), "{text}");
        assert!(
            text.contains(" mappings · 1 · changes · MAPPINGS · config "),
            "{text}"
        );
    }

    #[test]
    fn a_change_row_is_its_tick_its_mark_and_its_written_destination() {
        let (_world, mut app) = pending_push();
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("▌ [ ] + $ROOT/mirror/zshrc"), "{text}");
        assert!(
            text.contains("  [ ] ~ $ROOT/mirror/nvim/init.lua"),
            "{text}"
        );
        press(&mut app, " ");
        assert!(screen(&mut app, 100, 20).contains("[x] + $ROOT/mirror/zshrc"));
    }

    #[test]
    fn the_pane_follows_the_cursor_with_the_files_content_difference() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j");
        let text = screen(&mut app, 100, 24);
        assert!(text.contains("push would change · +1 -0"), "{text}");
        assert!(text.contains("@@ -1 +1,2 @@"), "{text}");
        assert!(text.contains("+set wrap"), "{text}");
        assert!(
            text.contains("mapping   $ROOT/local → $ROOT/mirror"),
            "{text}"
        );
    }

    #[test]
    fn the_pane_sits_beside_the_list_on_a_wide_terminal_and_is_gone_on_a_short_one() {
        let (_world, mut app) = pending_push();
        press(&mut app, "j");
        let wide = draw(&mut app, &Palette::plain(), 140, 20);
        assert!(wide[1].contains("changes · 2") && wide[1].contains("push would change"));
        let short = screen(&mut app, 80, 10);
        assert!(!short.contains("push would change"), "{short}");
        assert!(short.contains("changes · 2"), "{short}");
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
        assert!(lines[1].contains(" 2 of 2 "), "{}", lines[1]);
        assert!(!lines.join("\n").contains("changes · 2"));
        assert!(lines[19].contains("  esc   back"), "{}", lines[19]);
    }

    #[test]
    fn a_view_with_no_rows_says_so_calmly_and_counts_zero() {
        let world = World::new();
        let (_, mut app) = world.app("push");
        let text = screen(&mut app, 80, 12);
        assert!(text.contains("changes · 0"), "{text}");
        assert!(text.contains("everything is in sync"), "{text}");
        assert!(!text.contains('✖'), "{text}");

        let (_, mut status) = world.app("status");
        assert!(screen(&mut status, 80, 12).contains("machine and mirror agree"));
    }

    #[test]
    fn a_kept_filter_rides_in_the_title_with_matched_against_total() {
        let (_world, mut app) = pending_push();
        press(&mut app, "/zsh\n");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("changes · 1/2 · /zsh"), "{text}");
        press(&mut app, "/nothing-matches\n");
        assert!(screen(&mut app, 100, 20).contains("no rows match the filter"));
    }

    #[test]
    fn a_drift_row_spells_which_way_it_leans_and_why() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "y");
        let (_, mut app) = world.app("status");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(lines[0].ends_with("1 push 1 pull"), "{}", lines[0]);
        assert!(
            text.contains("[ ] push     $ROOT/local/mine  only on this machine"),
            "{text}"
        );
        assert!(
            text.contains("[ ] pull     $ROOT/local/theirs  only in the mirror"),
            "{text}"
        );
        assert!(lines[19].contains("   p    push") && lines[19].contains("   l    pull"));
    }

    #[test]
    fn a_confirmation_states_the_number_and_that_nothing_is_written_yet() {
        let (_world, mut app) = pending_push();
        press(&mut app, "A");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains("push 2 files to the mirror?"), "{text}");
        assert!(text.contains("nothing is written until y"), "{text}");
        assert!(lines[19].contains("   y    apply"), "{}", lines[19]);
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
        press(&mut app, "\t");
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
        assert_eq!(
            lines[11], "  j/k      a     space   enter     ?",
            "the lowest rank left"
        );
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
        app.snapshot.caveats.push(
            "dotfiles is 3 commits behind origin/main: git pull there before a dotsync pull".into(),
        );
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            lines[2].contains("! dotfiles is 3 commits behind origin/main"),
            "{}",
            lines[2]
        );
        assert!(lines[3].contains("[ ] +"), "{}", lines[3]);
    }

    #[test]
    fn a_change_is_painted_in_its_kinds_decision_and_the_selection_fills_its_row() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphSet::Ascii, &Table::new());
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let selected = &buffer[(8, 2)];
        let other = &buffer[(8, 3)];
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
        assert!(text.contains("no configuration yet"), "{text}");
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
    fn the_views_follow_the_title_as_its_meta_and_give_way_whole_when_the_row_is_short() {
        let (_world, mut app) = pending_push();
        let wide = draw(&mut app, &Palette::plain(), 100, 20);
        assert!(
            wide[1].starts_with("┏ changes · 2 · CHANGES · mappings · config ━"),
            "{}",
            wide[1]
        );
        let narrow = draw(&mut app, &Palette::plain(), 40, 12);
        assert!(narrow[1].starts_with("┏ changes · 2 ━"), "{}", narrow[1]);
        assert!(!narrow[1].contains("mappings"), "{}", narrow[1]);
    }

    #[test]
    fn a_list_behind_an_overlay_keeps_its_marker_and_weight_without_the_fill() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphSet::Ascii, &Table::new());
        press(&mut app, "?");
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(2, 2)].symbol(), "▌");
        let cell = &buffer[(5, 2)];
        assert_ne!(cell.bg, cli_ui::Theme::accent_dim(&palette));
        assert!(cell.modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn a_tables_header_is_uppercase_in_bold_secondary_text() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphSet::Ascii, &Table::new());
        press(&mut app, "\t");
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let header: String = (1..40)
            .map(|x| buffer[(x, 2)].symbol().to_string())
            .collect();
        assert!(header.contains("SOURCE"), "{header}");
        let at = 1 + header.find("SOURCE").unwrap() as u16;
        assert!(buffer[(at, 2)].modifier.contains(Modifier::BOLD));
        assert_eq!(buffer[(at, 2)].fg, cli_ui::Theme::text_secondary(&palette));
    }

    #[test]
    fn while_a_filter_is_typed_the_footer_is_the_shared_search_prompts() {
        let (_world, mut app) = pending_push();
        press(&mut app, "/z");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(
            lines[19],
            search_hints(&Palette::plain()).to_string().trim_end()
        );
        assert!(lines[1].contains("· /z▊"), "{}", lines[1]);
    }

    #[test]
    fn the_colour_depth_changes_colour_and_nothing_else() {
        let (_world, mut app) = pending_push();
        let frame_at = |app: &mut App, depth: Depth| {
            let palette = Palette::new(depth, GlyphSet::Ascii, &Table::new());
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
        assert!(text.contains(" changes · loading "), "{text}");
        assert!(text.contains("⠋ loading…"), "{text}");
        assert!(!text.contains("[ ]"), "{text}");
    }

    #[test]
    fn a_read_that_failed_names_its_cause_and_its_retry_key_and_is_never_an_empty_list() {
        let (_world, mut app) = pending_push();
        app.fail("mirror/nvim: Permission denied");
        let lines = draw(&mut app, &Palette::plain(), 100, 20);
        let text = lines.join("\n");
        assert!(text.contains(" changes · x count unknown "), "{text}");
        assert!(text.contains("✖ couldn't read the two sides"), "{text}");
        assert!(text.contains("mirror/nvim: Permission denied"), "{text}");
        assert!(!text.contains("everything is in sync"), "{text}");
        assert!(!text.contains("changes · 0"), "{text}");
        assert!(lines[19].contains("   R    retry"), "{}", lines[19]);
    }

    #[test]
    fn an_outcome_in_the_count_slot_is_the_titles_meta_in_its_own_colour() {
        let (_world, mut app) = pending_push();
        let palette = Palette::new(Depth::Indexed, GlyphSet::Ascii, &Table::new());
        app.fail("mirror: Permission denied");
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, &palette))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (0..40)
            .map(|x| buffer[(x, 1)].symbol().to_string())
            .collect();
        assert!(row.starts_with("┏ changes · x count unknown ━"), "{row}");
        assert_eq!(buffer[(2, 1)].fg, cli_ui::Theme::accent(&palette));
        assert_eq!(buffer[(12, 1)].fg, cli_ui::Theme::error(&palette));
    }

    #[test]
    fn the_footer_is_equal_slots_that_shorten_together_then_lose_hints_by_rank() {
        let (_world, mut app) = pending_push();
        let full = draw(&mut app, &Palette::plain(), 100, 20);
        assert_eq!(
            full[19],
            "  j/k   move       a    apply    space  tick     enter  diff       r    reverse    ?    keys"
        );
        let short = draw(&mut app, &Palette::plain(), 80, 20);
        assert_eq!(
            short[19],
            "  j/k   move   a    do   space  tick enter  diff   r    back   ?    keys"
        );
        let keys = draw(&mut app, &Palette::plain(), 50, 20);
        assert_eq!(keys[19], "  j/k      a     space   enter     r       ?");
    }
}
