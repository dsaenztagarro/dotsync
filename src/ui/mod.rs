//! The cockpit's palette and glyphs, named in this one module.
//!
//! [`tokens`] is generated from the design system's export and checked
//! against it by `cargo test --test tokens`, so a colour is never spelled
//! anywhere else. One precedence holds: the design system's tokens, then the
//! person's `[colors]` and `[icons]`. The classic line renderer is a
//! different renderer with its own fixed colours, never a third layer here.
//!
//! A screen draws only by calling a component: one of `cli_ui`'s shared
//! widgets, or one of dotsync's own in [`INVENTORY`].

pub mod components;
pub mod tokens;

use cli_ui::{GlyphForm, Glyphs, Theme};
use ratatui::style::{Color, Modifier, Style};
use toml::Table;

use crate::drift::Lean;
use crate::engine::Kind;
use crate::paths::Env;
use crate::render::{Colors, Icons};

/// dotsync's own components, each a function of its name in [`components`].
/// One is admitted when two views draw it, or when it draws something every
/// surface must spell the same way. A widget every terminal client needs
/// belongs in `cli_ui`.
pub const INVENTORY: &[&str] = &[
    "change_count",
    "change_mark",
    "diff_line",
    "flag_gutter",
    "lean_word",
    "path_cell",
    "scope_label",
    "tick",
];

/// The narrowest terminal a view is laid out for. Below it nothing reflows
/// further and the frame is clipped.
pub const MIN_WIDTH: u16 = 40;

/// One colour decision: its name as the export spells it, its exact colour,
/// and its xterm-256 index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub name: &'static str,
    pub rgb: (u8, u8, u8),
    pub indexed: u8,
}

/// One glyph decision in its three forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub name: &'static str,
    pub nerd: &'static str,
    pub unicode: &'static str,
    pub ascii: &'static str,
}

/// One Nerd Fonts icon the design system declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon {
    pub name: &'static str,
    pub nerd: &'static str,
}

/// How much colour the terminal is sent. There is no rung for the sixteen
/// ANSI slots: they belong to the person's theme, and painting with them
/// would be wrong colour that looks deliberate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Plain,
    Exact,
    Indexed,
}

impl Depth {
    pub fn word(self) -> &'static str {
        match self {
            Depth::Plain => "plain",
            Depth::Exact => "exact",
            Depth::Indexed => "indexed",
        }
    }

    /// Decided once: a terminal, `NO_COLOR` unset or empty, then what the
    /// terminal says it can draw, `COLORTERM` before `TERM`.
    pub fn of(terminal: bool, env: &Env) -> Depth {
        let set = |name: &str| env.get(name).unwrap_or_default();
        let colorterm = set("COLORTERM");
        if !terminal || !set("NO_COLOR").is_empty() {
            Depth::Plain
        } else if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            Depth::Exact
        } else if set("TERM").contains("256color") {
            Depth::Indexed
        } else {
            Depth::Plain
        }
    }
}

impl Glyph {
    /// The glyph in `form`.
    pub fn drawn(self, form: GlyphForm) -> &'static str {
        match form {
            GlyphForm::Nerd => self.nerd,
            GlyphForm::Unicode => self.unicode,
            GlyphForm::Ascii => self.ascii,
        }
    }
}

/// The form every glyph is drawn in: `cli_ui`'s rule, given the form `[ui]
/// glyphs` declares and the locale in force. Output that is not a terminal a
/// person reads never takes the icon-font form: where the rule chooses it
/// there, the plain form is drawn, as the line face always has.
pub fn glyph_form(terminal: bool, declared: Option<GlyphForm>, env: &Env) -> GlyphForm {
    let (lc_all, lc_ctype, lang) = (env.get("LC_ALL"), env.get("LC_CTYPE"), env.get("LANG"));
    let locale = cli_ui::locale(lc_all.as_deref(), lc_ctype.as_deref(), lang.as_deref());
    match cli_ui::glyph_form(declared, locale).form {
        GlyphForm::Nerd if !terminal => GlyphForm::Ascii,
        form => form,
    }
}

/// The eight marks of the change and flag vocabulary in `form`, each
/// followed by its one-cell gap, with `[icons]` on top.
pub fn icons(form: GlyphForm, raw: &Table) -> Icons {
    let spaced = |glyph: Glyph| format!("{} ", glyph.drawn(form));
    Icons {
        force: spaced(tokens::GLYPH_FLAG_FORCE),
        only: spaced(tokens::GLYPH_FLAG_ONLY),
        ignore: spaced(tokens::GLYPH_FLAG_IGNORE),
        invalid: spaced(tokens::GLYPH_FLAG_INVALID),
        hook: spaced(tokens::GLYPH_FLAG_HOOKS),
        created: spaced(tokens::GLYPH_CHANGE_ADDED),
        updated: spaced(tokens::GLYPH_CHANGE_MODIFIED),
        removed: spaced(tokens::GLYPH_CHANGE_REMOVED),
    }
    .overridden(raw)
}

/// The token set resolved to what this terminal draws, with the person's
/// overrides. Everything that paints asks it, so no call site branches on
/// what the terminal can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    depth: Depth,
    glyphs: GlyphForm,
    colors: Colors,
    pub icons: Icons,
}

impl Palette {
    pub fn new(depth: Depth, glyphs: GlyphForm, raw: &Table) -> Palette {
        Palette {
            depth,
            glyphs,
            colors: Colors::load(raw),
            icons: icons(glyphs, raw),
        }
    }

    /// A palette for tests and for output that is never coloured.
    pub fn plain() -> Palette {
        Palette::new(Depth::Plain, GlyphForm::Ascii, &Table::new())
    }

    pub fn depth(&self) -> Depth {
        self.depth
    }

    pub fn glyph_form(&self) -> GlyphForm {
        self.glyphs
    }

    pub fn glyph(&self, glyph: Glyph) -> &'static str {
        glyph.drawn(self.glyphs)
    }

    /// The colour `token` paints in; none when the palette is plain.
    pub fn colour(&self, token: Token) -> Option<Color> {
        match self.depth {
            Depth::Plain => None,
            Depth::Exact => Some(Color::Rgb(token.rgb.0, token.rgb.1, token.rgb.2)),
            Depth::Indexed => Some(Color::Indexed(token.indexed)),
        }
    }

    /// How `token` is written at this depth: `#rrggbb`, the index, or none.
    pub fn value(&self, token: Token) -> Option<String> {
        match self.colour(token)? {
            Color::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
            Color::Indexed(index) => Some(index.to_string()),
            _ => None,
        }
    }

    /// `text` in `token`'s foreground for a plain stream; `text` alone when
    /// the palette is plain.
    pub fn paint(&self, token: Token, text: &str) -> String {
        match self.colour(token) {
            Some(Color::Rgb(r, g, b)) => format!("\x1b[38;2;{r};{g};{b}m{text}\x1b[39m"),
            Some(Color::Indexed(index)) => format!("\x1b[38;5;{index}m{text}\x1b[39m"),
            _ => text.to_string(),
        }
    }

    /// The foreground `token` paints, the terminal's own when plain.
    pub fn style(&self, token: Token) -> Style {
        match self.colour(token) {
            Some(colour) => Style::default().fg(colour),
            None => Style::default(),
        }
    }

    /// A change kind's colour: the person's `[colors]` index when they set
    /// one, the design system's decision otherwise.
    pub fn change(&self, kind: Kind) -> Style {
        let (token, user) = match kind {
            Kind::Added => (tokens::CHANGE_ADDED, self.colors.additions),
            Kind::Modified => (tokens::CHANGE_MODIFIED, self.colors.modifications),
            Kind::Removed => (tokens::CHANGE_REMOVED, self.colors.removals),
        };
        match (self.depth, user) {
            (Depth::Plain, _) => Style::default(),
            (_, Some(index)) => Style::default().fg(Color::Indexed(index)),
            (_, None) => self.style(token),
        }
    }

    /// Which way a difference leans, in its decision. One nothing classifies
    /// stays in secondary text, and every lean is spelled in its word.
    pub fn lean(&self, lean: Lean) -> Style {
        match lean {
            Lean::Push => self.style(tokens::LEAN_PUSH),
            Lean::Pull => self.style(tokens::LEAN_PULL),
            Lean::Conflict => self
                .style(tokens::LEAN_CONFLICT)
                .add_modifier(Modifier::BOLD),
            Lean::Unknown => self.style(tokens::TEXT_SECONDARY),
        }
    }

    pub fn force(&self) -> Style {
        self.style(tokens::FLAG_FORCE)
    }

    pub fn invalid(&self) -> Style {
        self.style(tokens::FLAG_INVALID)
    }

    pub fn warning(&self) -> Style {
        self.style(tokens::WARNING)
    }

    fn role(&self, token: Token) -> Color {
        self.colour(token).unwrap_or(Color::Reset)
    }
}

impl Theme for Palette {
    fn accent(&self) -> Color {
        self.role(tokens::ACCENT)
    }
    fn accent_dim(&self) -> Color {
        self.role(tokens::ACCENT_DIM)
    }
    fn text_secondary(&self) -> Color {
        self.role(tokens::TEXT_SECONDARY)
    }
    fn text_inverse(&self) -> Color {
        self.role(tokens::TEXT_INVERSE)
    }
    fn rule(&self) -> Color {
        self.role(tokens::RULE)
    }
    fn error(&self) -> Color {
        self.role(tokens::ERROR)
    }
    fn notice_success(&self) -> Color {
        self.role(tokens::NOTICE_SUCCESS)
    }
    fn notice_warning(&self) -> Color {
        self.role(tokens::NOTICE_WARNING)
    }
    fn warning(&self) -> Color {
        self.role(tokens::WARNING)
    }
    fn ribbon(&self) -> Color {
        self.role(tokens::RIBBON)
    }
    fn ribbon_key(&self) -> Color {
        self.role(tokens::RIBBON_KEY)
    }
    fn ribbon_label(&self) -> Color {
        self.role(tokens::RIBBON_LABEL)
    }
    fn glyphs(&self) -> Glyphs {
        Glyphs {
            level_info: self.glyph(tokens::GLYPH_LEVEL_INFO),
            level_success: self.glyph(tokens::GLYPH_LEVEL_SUCCESS),
            level_warn: self.glyph(tokens::GLYPH_LEVEL_WARN),
            level_error: self.glyph(tokens::GLYPH_LEVEL_ERROR),
            punct_dash: self.glyph(tokens::GLYPH_PUNCT_DASH),
            punct_ellipsis: self.glyph(tokens::GLYPH_PUNCT_ELLIPSIS),
            key_enter: self.glyph(tokens::GLYPH_KEY_ENTER),
            key_space: self.glyph(tokens::GLYPH_KEY_SPACE),
            spinner: self.glyph(tokens::GLYPH_SPINNER),
            ribbon_open: self.glyph(tokens::GLYPH_RIBBON_OPEN),
            ribbon_close: self.glyph(tokens::GLYPH_RIBBON_CLOSE),
            scroll_up: self.glyph(tokens::GLYPH_SCROLL_UP),
            scroll_down: self.glyph(tokens::GLYPH_SCROLL_DOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> Table {
        text.parse().unwrap()
    }

    #[test]
    fn colour_needs_a_terminal_and_no_color_unset_and_follows_what_the_terminal_claims() {
        let env = |pairs: &[(&str, &str)]| Env::fixed(pairs.iter().map(|(k, v)| (*k, *v)));
        assert_eq!(
            Depth::of(false, &env(&[("COLORTERM", "truecolor")])),
            Depth::Plain
        );
        assert_eq!(
            Depth::of(true, &env(&[("COLORTERM", "truecolor"), ("NO_COLOR", "1")])),
            Depth::Plain
        );
        assert_eq!(
            Depth::of(true, &env(&[("COLORTERM", "truecolor")])),
            Depth::Exact
        );
        assert_eq!(
            Depth::of(true, &env(&[("TERM", "xterm-256color")])),
            Depth::Indexed
        );
        assert_eq!(Depth::of(true, &env(&[("TERM", "xterm")])), Depth::Plain);
    }

    #[test]
    fn a_token_paints_exact_or_indexed_and_nothing_when_plain() {
        let exact = Palette::new(Depth::Exact, GlyphForm::Ascii, &Table::new());
        let indexed = Palette::new(Depth::Indexed, GlyphForm::Ascii, &Table::new());
        assert_eq!(
            exact.colour(tokens::ACCENT),
            Some(Color::Rgb(0x87, 0x87, 0xff))
        );
        assert_eq!(indexed.colour(tokens::ACCENT), Some(Color::Indexed(105)));
        assert_eq!(Palette::plain().colour(tokens::ACCENT), None);
        assert_eq!(Palette::plain().accent(), Color::Reset);
    }

    #[test]
    fn a_users_colour_overrides_the_design_systems_for_that_change_kind_alone() {
        let palette = Palette::new(
            Depth::Indexed,
            GlyphForm::Ascii,
            &raw("[colors]\ndiff_additions = 46\n"),
        );
        assert_eq!(palette.change(Kind::Added).fg, Some(Color::Indexed(46)));
        assert_eq!(
            palette.change(Kind::Removed).fg,
            Some(Color::Indexed(tokens::CHANGE_REMOVED.indexed))
        );
    }

    fn env(pairs: &[(&str, &str)]) -> Env {
        Env::fixed(pairs.iter().map(|(k, v)| (*k, *v)))
    }

    #[test]
    fn a_utf8_terminal_draws_the_icon_font_form_unless_the_config_declares_another() {
        for utf8 in [env(&[("LANG", "en_GB.UTF-8")]), env(&[])] {
            assert_eq!(glyph_form(true, None, &utf8), GlyphForm::Nerd);
            for form in GlyphForm::ALL {
                assert_eq!(glyph_form(true, Some(form), &utf8), form);
            }
        }
    }

    #[test]
    fn a_terminal_in_another_character_set_draws_ascii_whatever_the_config_declares() {
        let c = env(&[("LC_ALL", "C"), ("LANG", "en_GB.UTF-8")]);
        assert_eq!(glyph_form(true, None, &c), GlyphForm::Ascii);
        for form in GlyphForm::ALL {
            assert_eq!(glyph_form(true, Some(form), &c), GlyphForm::Ascii);
        }
    }

    #[test]
    fn output_that_is_not_a_terminal_never_takes_the_icon_font_form() {
        let utf8 = env(&[("LANG", "en_GB.UTF-8")]);
        assert_eq!(glyph_form(false, None, &utf8), GlyphForm::Ascii);
        assert_eq!(
            glyph_form(false, Some(GlyphForm::Nerd), &utf8),
            GlyphForm::Ascii
        );
        assert_eq!(
            glyph_form(false, Some(GlyphForm::Unicode), &utf8),
            GlyphForm::Unicode
        );
        assert_eq!(
            icons(glyph_form(false, None, &utf8), &Table::new()),
            Icons::ascii()
        );
    }

    #[test]
    fn the_change_and_flag_marks_follow_the_form() {
        assert_eq!(icons(GlyphForm::Ascii, &Table::new()), Icons::ascii());
        assert_eq!(
            icons(GlyphForm::Nerd, &Table::new()).created,
            format!("{} ", tokens::GLYPH_CHANGE_ADDED.nerd)
        );
    }

    #[test]
    fn the_shared_widgets_draw_every_mark_in_the_form_chosen() {
        for form in GlyphForm::ALL {
            let palette = Palette::new(Depth::Plain, form, &Table::new());
            let glyphs = palette.glyphs();
            assert_eq!(glyphs.key("enter"), tokens::GLYPH_KEY_ENTER.drawn(form));
            assert_eq!(glyphs.key("space"), tokens::GLYPH_KEY_SPACE.drawn(form));
            assert_eq!(glyphs.level_error, tokens::GLYPH_LEVEL_ERROR.drawn(form));
            assert_eq!(glyphs.spinner, tokens::GLYPH_SPINNER.drawn(form));
            assert_eq!(glyphs.ribbon_open, tokens::GLYPH_RIBBON_OPEN.drawn(form));
            assert_eq!(glyphs.ribbon_close, tokens::GLYPH_RIBBON_CLOSE.drawn(form));
        }
    }

    #[test]
    fn a_users_icon_overrides_the_chosen_form() {
        let icons = icons(GlyphForm::Nerd, &raw("[icons]\nforce = \"F \"\n"));
        assert_eq!(icons.force, "F ");
        assert_eq!(icons.only, format!("{} ", tokens::GLYPH_FLAG_ONLY.nerd));
    }

    #[test]
    fn every_decision_the_palette_reads_is_in_the_vendored_set() {
        for token in [
            tokens::ACCENT,
            tokens::ACCENT_DIM,
            tokens::RULE,
            tokens::TEXT_SECONDARY,
            tokens::TEXT_INVERSE,
            tokens::ERROR,
            tokens::WARNING,
            tokens::NOTICE_SUCCESS,
            tokens::NOTICE_WARNING,
            tokens::RIBBON,
            tokens::RIBBON_KEY,
            tokens::RIBBON_LABEL,
            tokens::CHANGE_ADDED,
            tokens::CHANGE_MODIFIED,
            tokens::CHANGE_REMOVED,
            tokens::FLAG_FORCE,
            tokens::FLAG_INVALID,
            tokens::LEAN_PUSH,
            tokens::LEAN_PULL,
            tokens::LEAN_CONFLICT,
        ] {
            assert!(tokens::DECISIONS.contains(&token), "{}", token.name);
        }
    }
}
