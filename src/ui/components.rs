//! dotsync's own components: the pieces of the change and flag vocabulary
//! that more than one view draws. Each takes plain values and the palette,
//! never a screen's state, and each is listed in [`super::INVENTORY`].

use cli_ui::{GlyphForm, Styles};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::drift::Lean;
use crate::engine::Kind;
use crate::paths;
use crate::textdiff;

use super::{Palette, tokens};

/// The cells `text` takes on screen.
pub fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// `text` cut in the middle to `max` cells, keeping about twice as much of
/// its tail as of its head: the file name is what a reader scans for.
pub fn truncate_middle(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    match max {
        0 => String::new(),
        1 => "…".to_string(),
        _ => {
            let head = (max - 1) / 3;
            let tail = max - 1 - head;
            let mut out: String = chars[..head].iter().collect();
            out.push('…');
            out.extend(&chars[chars.len() - tail..]);
            out
        }
    }
}

fn mark_of(icon: &str) -> &str {
    icon.trim_end()
}

/// One change kind as its glyph in its colour. A glyph the person hid draws
/// nothing.
pub fn change_mark(kind: Kind, palette: &Palette) -> Span<'static> {
    let icon = match kind {
        Kind::Added => &palette.icons.created,
        Kind::Modified => &palette.icons.updated,
        Kind::Removed => &palette.icons.removed,
    };
    Span::styled(mark_of(icon).to_string(), palette.change(kind))
}

/// Which of a mapping's five flags are set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Flags {
    pub force: bool,
    pub only: bool,
    pub ignore: bool,
    pub hooks: bool,
    pub invalid: bool,
}

impl Flags {
    pub fn any(self) -> bool {
        self.force || self.only || self.ignore || self.hooks || self.invalid
    }

    pub fn union(self, other: Flags) -> Flags {
        Flags {
            force: self.force || other.force,
            only: self.only || other.only,
            ignore: self.ignore || other.ignore,
            hooks: self.hooks || other.hooks,
            invalid: self.invalid || other.invalid,
        }
    }
}

/// A row's flags, one fixed column each so a flag reads vertically. A column
/// exists only for a flag some row in `shown` carries, and a flag whose glyph
/// the person hid gives its column up.
pub fn flag_gutter(flags: Flags, shown: Flags, palette: &Palette) -> Vec<Span<'static>> {
    let secondary = palette.style(tokens::TEXT_SECONDARY);
    let columns = [
        (
            flags.force,
            shown.force,
            &palette.icons.force,
            palette.force(),
        ),
        (flags.only, shown.only, &palette.icons.only, secondary),
        (flags.ignore, shown.ignore, &palette.icons.ignore, secondary),
        (flags.hooks, shown.hooks, &palette.icons.hook, secondary),
        (
            flags.invalid,
            shown.invalid,
            &palette.icons.invalid,
            palette.invalid(),
        ),
    ];
    let mut spans = Vec::new();
    for (set, column, icon, style) in columns {
        let mark = mark_of(icon);
        if !column || mark.is_empty() {
            continue;
        }
        let cell = if set {
            Span::styled(format!("{mark} "), style)
        } else {
            Span::raw(" ".repeat(width(mark) + 1))
        };
        spans.push(cell);
    }
    spans
}

/// A path cut to `max` cells with each `$VAR` segment in bold. No decision
/// exists for a variable segment, so weight carries it, never a hue.
pub fn path_cell(path: &str, max: usize, base: Style) -> Vec<Span<'static>> {
    let shown = truncate_middle(path, max);
    let mut spans = Vec::new();
    let mut last = 0;
    for (start, end) in paths::env_var_spans(&shown) {
        if start > last {
            spans.push(Span::styled(shown[last..start].to_string(), base));
        }
        spans.push(Span::styled(
            shown[start..end].to_string(),
            base.add_modifier(Modifier::BOLD),
        ));
        last = end;
    }
    if last < shown.len() {
        spans.push(Span::styled(shown[last..].to_string(), base));
    }
    spans
}

/// A mapping's pending changes as `+3 ~1 -2`, each part in its kind's mark
/// and colour, and a quiet mark when it has none.
pub fn change_count(
    added: usize,
    modified: usize,
    removed: usize,
    palette: &Palette,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (count, kind) in [
        (added, Kind::Added),
        (modified, Kind::Modified),
        (removed, Kind::Removed),
    ] {
        if count == 0 {
            continue;
        }
        if !spans.is_empty() {
            spans.push(Span::raw(" "));
        }
        let mark = change_mark(kind, palette);
        spans.push(Span::styled(format!("{}{count}", mark.content), mark.style));
    }
    if spans.is_empty() {
        spans.push(Span::styled("·", palette.muted()));
    }
    spans
}

/// A mapping row rewritten as which root it lives under and the path beneath.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    /// `config`, `home`, `abs → config`, or a variable's own name.
    pub label: String,
    /// The path beneath the source root; `·` for the root itself.
    pub path: String,
    /// The path beneath the destination root, when it is not `path` again.
    pub dest: Option<String>,
    /// Whether either side is rooted in a variable at all.
    pub rooted: bool,
}

const KNOWN_ROOTS: &[(&str, &str)] = &[
    ("HOME", "home"),
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_DATA_HOME", "data"),
    ("XDG_CACHE_HOME", "cache"),
    ("XDG_BIN_HOME", "bin"),
];

fn split_root(path: &str) -> (Option<&str>, &str) {
    match paths::env_var_spans(path).first() {
        Some(&(0, end)) => (Some(&path[1..end]), path[end..].trim_start_matches('/')),
        _ => (None, path),
    }
}

fn root_name(variable: Option<&str>) -> String {
    let Some(variable) = variable else {
        return "abs".to_string();
    };
    let base = variable.strip_suffix("_MIRROR").unwrap_or(variable);
    KNOWN_ROOTS
        .iter()
        .find(|(name, _)| *name == base)
        .map(|(_, short)| short.to_string())
        .unwrap_or_else(|| base.to_string())
}

fn or_root_mark(tail: &str) -> String {
    if tail.is_empty() {
        "·".to_string()
    } else {
        tail.to_string()
    }
}

/// The root a mapping's two written paths live under, lifted out of them, so
/// a list shows it once a row and never repeats the destination when it is
/// the source path again under the mirror's twin root.
pub fn scope_label(src: &str, dest: &str) -> Scope {
    let (src_var, src_tail) = split_root(src);
    let (dest_var, dest_tail) = split_root(dest);
    let same_root =
        src_var.is_some() && root_name(src_var) == root_name(dest_var) && dest_var.is_some();
    Scope {
        label: if same_root {
            root_name(src_var)
        } else {
            format!("{} → {}", root_name(src_var), root_name(dest_var))
        },
        path: or_root_mark(src_tail),
        dest: (!(src_var.is_some() && dest_var.is_some() && src_tail == dest_tail))
            .then(|| or_root_mark(dest_tail)),
        rooted: src_var.is_some() || dest_var.is_some(),
    }
}

/// One line of a content diff: its sign is the first cell, so an added line
/// and a removed one differ without colour.
pub fn diff_line(line: &textdiff::Line, palette: &Palette) -> Line<'static> {
    let (text, style) = match line {
        textdiff::Line::Hunk(text) => (text.clone(), palette.muted()),
        textdiff::Line::Context(text) => (format!(" {text}"), Style::default()),
        textdiff::Line::Added(text) => (format!("+{text}"), palette.change(Kind::Added)),
        textdiff::Line::Removed(text) => (format!("-{text}"), palette.change(Kind::Removed)),
        textdiff::Line::Note(text) => (text.clone(), palette.muted()),
    };
    Line::from(Span::styled(text.replace('\t', "    "), style))
}

/// Which way a difference leans, as its word in a fixed eight cells.
pub fn lean_word(lean: Lean, palette: &Palette) -> Span<'static> {
    Span::styled(format!("{:<8}", lean.word()), palette.lean(lean))
}

/// Whether a row is ticked for the next apply: the check decision, alone
/// where it is itself a box, in the icon-font and Unicode forms. The ASCII
/// form's decision is a letter, so there the brackets draw the box. The two
/// states are one width in each form.
pub fn tick(ticked: bool, palette: &Palette) -> Span<'static> {
    let (glyph, style) = if ticked {
        (tokens::GLYPH_CHECK_ON, palette.emphasis())
    } else {
        (tokens::GLYPH_CHECK_OFF, palette.muted())
    };
    let mark = palette.glyph(glyph);
    match palette.glyph_form() {
        GlyphForm::Ascii => Span::styled(format!("[{mark}]"), style),
        GlyphForm::Nerd | GlyphForm::Unicode => Span::styled(mark, style),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Depth, INVENTORY};
    use ratatui::style::Color;
    use toml::Table;

    fn indexed(raw: &str) -> Palette {
        Palette::new(
            Depth::Indexed,
            GlyphForm::Ascii,
            &raw.parse::<Table>().unwrap(),
        )
    }

    fn text(spans: &[Span]) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn the_inventory_is_closed() {
        let source = include_str!("components.rs");
        for component in INVENTORY {
            assert!(
                source.contains(&format!("pub fn {component}(")),
                "{component} is listed and not a component"
            );
            assert!(
                source.contains(&format!("    fn {component}_")),
                "{component} is listed and nothing tests it on its own"
            );
        }
        let declared = source.matches("\n/// ").count();
        assert!(declared >= INVENTORY.len());
    }

    #[test]
    fn change_mark_is_the_kinds_glyph_in_the_kinds_colour() {
        let mark = change_mark(Kind::Removed, &indexed(""));
        assert_eq!(mark.content, "-");
        assert_eq!(
            mark.style.fg,
            Some(Color::Indexed(tokens::CHANGE_REMOVED.indexed))
        );
    }

    #[test]
    fn change_mark_draws_nothing_for_a_glyph_the_person_hid() {
        let palette = indexed("[icons]\ndiff_created = \"\"\n");
        assert_eq!(change_mark(Kind::Added, &palette).content, "");
    }

    #[test]
    fn flag_gutter_gives_each_flag_its_own_column_whatever_else_the_row_carries() {
        let palette = indexed("");
        let shown = Flags {
            force: true,
            ignore: true,
            invalid: true,
            ..Flags::default()
        };
        let both = flag_gutter(
            Flags {
                force: true,
                ignore: true,
                ..Flags::default()
            },
            shown,
            &palette,
        );
        let last = flag_gutter(
            Flags {
                invalid: true,
                ..Flags::default()
            },
            shown,
            &palette,
        );
        assert_eq!(text(&both), "! x   ");
        assert_eq!(text(&last), "    ? ");
    }

    #[test]
    fn flag_gutter_colours_only_the_two_flags_that_change_what_a_run_does() {
        let palette = indexed("");
        let all = Flags {
            force: true,
            only: true,
            ignore: true,
            hooks: true,
            invalid: true,
        };
        let colours: Vec<Option<Color>> = flag_gutter(all, all, &palette)
            .iter()
            .map(|span| span.style.fg)
            .collect();
        let secondary = Some(Color::Indexed(tokens::TEXT_SECONDARY.indexed));
        assert_eq!(
            colours,
            [
                Some(Color::Indexed(tokens::FLAG_FORCE.indexed)),
                secondary,
                secondary,
                secondary,
                Some(Color::Indexed(tokens::FLAG_INVALID.indexed)),
            ]
        );
    }

    #[test]
    fn flag_gutter_drops_the_column_of_a_hidden_flag_and_of_a_flag_no_row_carries() {
        let palette = indexed("[icons]\nonly = \"\"\n");
        let flags = Flags {
            force: true,
            only: true,
            ..Flags::default()
        };
        assert_eq!(text(&flag_gutter(flags, flags, &palette)), "! ");
        assert!(flag_gutter(Flags::default(), Flags::default(), &palette).is_empty());
    }

    #[test]
    fn path_cell_sets_each_variable_segment_in_bold() {
        let spans = path_cell("$XDG_CONFIG_HOME/nvim", 40, Style::default());
        assert_eq!(spans[0].content, "$XDG_CONFIG_HOME");
        assert!(spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(spans[1].content, "/nvim");
        assert!(!spans[1].style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn path_cell_cuts_in_the_middle_and_keeps_more_of_the_tail() {
        let cut = text(&path_cell(
            "/opt/homebrew/etc/postgresql/pg.conf",
            16,
            Style::default(),
        ));
        assert_eq!(cut, "/opt/…ql/pg.conf");
        assert_eq!(width(&cut), 16);
        assert_eq!(truncate_middle("short", 16), "short");
    }

    #[test]
    fn change_count_names_each_kind_with_its_mark_and_is_quiet_when_there_are_none() {
        let palette = indexed("");
        assert_eq!(text(&change_count(3, 1, 2, &palette)), "+3 ~1 -2");
        assert_eq!(text(&change_count(0, 4, 0, &palette)), "~4");
        assert_eq!(text(&change_count(0, 0, 0, &palette)), "·");
    }

    #[test]
    fn scope_label_names_the_root_once_and_leaves_a_repeated_destination_out() {
        let scope = scope_label("$XDG_CONFIG_HOME/nvim", "$XDG_CONFIG_HOME_MIRROR/nvim");
        assert_eq!(scope.label, "config");
        assert_eq!(scope.path, "nvim");
        assert_eq!(scope.dest, None);
        assert!(scope.rooted);
    }

    #[test]
    fn scope_label_says_both_roots_when_they_differ_and_marks_a_bare_root() {
        let crossed = scope_label("/opt/pg.conf", "$XDG_CONFIG_HOME_MIRROR/postgresql/pg.conf");
        assert_eq!(crossed.label, "abs → config");
        assert_eq!(crossed.path, "/opt/pg.conf");
        assert_eq!(crossed.dest.as_deref(), Some("postgresql/pg.conf"));

        let root = scope_label("$HOME", "$HOME_MIRROR");
        assert_eq!((root.label.as_str(), root.path.as_str()), ("home", "·"));

        let renamed = scope_label("$DOTS/a", "$DOTS_MIRROR/b");
        assert_eq!(renamed.label, "DOTS");
        assert_eq!(renamed.dest.as_deref(), Some("b"));

        assert!(!scope_label("/a", "/b").rooted);
    }

    #[test]
    fn diff_line_leads_with_its_sign_so_colour_is_never_the_only_carrier() {
        let palette = Palette::plain();
        let added = diff_line(&textdiff::Line::Added("x".into()), &palette);
        let removed = diff_line(&textdiff::Line::Removed("x".into()), &palette);
        let context = diff_line(&textdiff::Line::Context("x".into()), &palette);
        assert_eq!(added.spans[0].content, "+x");
        assert_eq!(removed.spans[0].content, "-x");
        assert_eq!(context.spans[0].content, " x");
    }

    #[test]
    fn lean_word_spells_the_direction_in_a_fixed_width() {
        let palette = indexed("");
        for lean in [Lean::Push, Lean::Pull, Lean::Conflict, Lean::Unknown] {
            assert_eq!(width(&lean_word(lean, &palette).content), 8);
        }
        assert_eq!(lean_word(Lean::Conflict, &palette).content, "conflict");
    }

    #[test]
    fn tick_is_its_check_decision_alone_where_that_is_a_box_and_bracketed_in_ascii() {
        for form in GlyphForm::ALL {
            let palette = Palette::new(Depth::Plain, form, &Table::new());
            let (on, off) = (tick(true, &palette), tick(false, &palette));
            let (mark_on, mark_off) = (
                tokens::GLYPH_CHECK_ON.drawn(form),
                tokens::GLYPH_CHECK_OFF.drawn(form),
            );
            if form == GlyphForm::Ascii {
                assert_eq!(on.content, format!("[{mark_on}]"));
                assert_eq!(off.content, format!("[{mark_off}]"));
            } else {
                assert_eq!((&*on.content, &*off.content), (mark_on, mark_off));
                assert_eq!(width(&on.content), 1);
            }
            assert_ne!(on.content, off.content);
            assert_eq!(width(&on.content), width(&off.content));
        }
        assert_eq!(tick(true, &Palette::plain()).content, "[x]");
        assert_eq!(tick(false, &Palette::plain()).content, "[-]");
    }
}
