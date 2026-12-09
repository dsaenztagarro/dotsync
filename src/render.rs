//! The classic line renderer: what a pipe, a script and an unattended run
//! receive. Its colours and glyphs are the Ruby original's, never the design
//! system's tokens, because this output is a contract scripts compare.

use std::io::Write;

use toml::{Table, Value};

/// The xterm-256 indices of the three change kinds, overridable in `[colors]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub additions: Option<u8>,
    pub modifications: Option<u8>,
    pub removals: Option<u8>,
}

impl Colors {
    pub fn load(raw: &Table) -> Colors {
        let index = |key: &str| {
            raw.get("colors")
                .and_then(|colors| colors.get(key))
                .and_then(Value::as_integer)
                .and_then(|value| u8::try_from(value).ok())
        };
        Colors {
            additions: index("diff_additions"),
            modifications: index("diff_modifications"),
            removals: index("diff_removals"),
        }
    }
}

/// The eight marks, each overridable in `[icons]`; an empty one is hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icons {
    pub force: String,
    pub only: String,
    pub ignore: String,
    pub invalid: String,
    pub hook: String,
    pub created: String,
    pub updated: String,
    pub removed: String,
}

impl Icons {
    /// The plain-character defaults, each followed by its one-space gap.
    pub fn ascii() -> Icons {
        Icons {
            force: "! ".into(),
            only: "> ".into(),
            ignore: "x ".into(),
            invalid: "? ".into(),
            hook: "@ ".into(),
            created: "+ ".into(),
            updated: "~ ".into(),
            removed: "- ".into(),
        }
    }

    /// The same set with the configuration's `[icons]` applied.
    pub fn overridden(mut self, raw: &Table) -> Icons {
        let Some(Value::Table(icons)) = raw.get("icons") else {
            return self;
        };
        for (key, slot) in [
            ("force", &mut self.force),
            ("only", &mut self.only),
            ("ignore", &mut self.ignore),
            ("invalid", &mut self.invalid),
            ("hook", &mut self.hook),
            ("diff_created", &mut self.created),
            ("diff_updated", &mut self.updated),
            ("diff_removed", &mut self.removed),
        ] {
            if let Some(Value::String(icon)) = icons.get(key) {
                *slot = icon.clone();
            }
        }
        self
    }

    /// Which of the eight the configuration overrides, by `[icons]` key.
    pub fn overrides(raw: &Table) -> Vec<String> {
        match raw.get("icons") {
            Some(Value::Table(icons)) => icons.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }
}

/// Lines with an optional 256-colour foreground, bold and a leading icon. No
/// escape is written when colour is off.
pub struct Logger<'a> {
    out: &'a mut dyn Write,
    color: bool,
}

impl<'a> Logger<'a> {
    pub fn new(out: &'a mut dyn Write, color: bool) -> Logger<'a> {
        Logger { out, color }
    }

    pub fn log(&mut self, message: &str, color: Option<u8>, bold: bool, icon: &str) {
        let mut line = String::new();
        if let (true, Some(color)) = (self.color, color) {
            line.push_str(&format!("\x1b[38;5;{color}m"));
        }
        if self.color && bold {
            line.push_str("\x1b[1m");
        }
        line.push_str(icon);
        line.push_str(message);
        if self.color && color.is_some() {
            line.push_str("\x1b[0m");
        }
        let _ = writeln!(self.out, "{line}");
    }

    pub fn print(&mut self, message: &str) {
        let _ = write!(self.out, "{message}");
        let _ = self.out.flush();
    }

    pub fn plain(&mut self, message: &str) {
        self.log(message, None, false, "");
    }
    pub fn info(&mut self, message: &str, icon: &str) {
        self.log(message, Some(103), true, icon);
    }
    pub fn action(&mut self, message: &str) {
        self.log(message, Some(153), true, "");
    }
    pub fn error(&mut self, message: &str) {
        self.log(message, Some(196), true, "");
    }
    pub fn gray(&mut self, message: &str) {
        self.log(message, Some(240), false, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_carries_no_escape_when_colour_is_off() {
        let mut out = Vec::new();
        Logger::new(&mut out, false).info("Mappings:", "@ ");
        assert_eq!(String::from_utf8(out).unwrap(), "@ Mappings:\n");
    }

    #[test]
    fn a_coloured_line_opens_with_its_index_and_resets_at_its_end() {
        let mut out = Vec::new();
        Logger::new(&mut out, true).log("x", Some(34), false, "+ ");
        assert_eq!(String::from_utf8(out).unwrap(), "\x1b[38;5;34m+ x\x1b[0m\n");
    }

    #[test]
    fn the_configuration_replaces_single_icons_and_may_hide_one() {
        let raw: Table = "[icons]\nforce = \"F \"\nonly = \"\"\n".parse().unwrap();
        let icons = Icons::ascii().overridden(&raw);
        assert_eq!(icons.force, "F ");
        assert_eq!(icons.only, "");
        assert_eq!(icons.ignore, "x ");
        assert_eq!(Icons::overrides(&raw), ["force", "only"]);
    }
}
