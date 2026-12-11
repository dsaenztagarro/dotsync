//! What a verb leaves on a terminal when it has no list to show: a headline
//! behind the level's glyph, the facts as labelled rows, and one closing line
//! saying what was and was not changed. A pipe gets the plain lines the
//! earlier versions printed instead, which stay a contract.

use crate::error::{ConfigError, ConfigErrorKind};
use crate::paths::{self, Env};
use crate::ui::{Palette, tokens};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub headline: String,
    pub facts: Vec<(&'static str, String)>,
    pub closing: Option<String>,
}

const UNCHANGED: &str = "stopped before reading a dotfile — nothing was changed";

impl Outcome {
    /// A configuration that could not be used, with every file read on the
    /// way and the one that failed marked.
    pub fn config_error(error: &ConfigError, env: &Env) -> Outcome {
        let mut lines = error
            .message
            .lines()
            .map(|line| line.trim_start_matches("Config Error: "));
        let first = lines.next().unwrap_or_default().to_string();
        if error.kind == ConfigErrorKind::Missing {
            let looked = first
                .split_once(": ")
                .map(|(_, path)| path)
                .unwrap_or(&first);
            return Outcome {
                ok: false,
                headline: "no configuration found".to_string(),
                facts: vec![
                    ("looked at", paths::tilde(looked, env)),
                    (
                        "next",
                        "run `dotsync setup` to write a starter there".to_string(),
                    ),
                ],
                closing: Some(UNCHANGED.to_string()),
            };
        }
        let last = error.chain.len().saturating_sub(1);
        let mut facts: Vec<(&'static str, String)> = error
            .chain
            .iter()
            .enumerate()
            .map(|(at, file)| {
                let label = if at == 0 { "file" } else { "reads" };
                let mark = if at == last { "  fails here" } else { "" };
                (label, format!("{}{mark}", paths::tilde(file, env)))
            })
            .collect();
        facts.push(("problem", first));
        facts.extend(
            lines
                .filter(|line| !line.trim().is_empty())
                .map(|line| ("", line.to_string())),
        );
        Outcome {
            ok: false,
            headline: "couldn't read the configuration".to_string(),
            facts,
            closing: Some(UNCHANGED.to_string()),
        }
    }

    /// The block as lines, the glyph in its level's colour and each label and
    /// the closing line in secondary text.
    pub fn lines(&self, palette: &Palette) -> Vec<String> {
        let (glyph, token) = if self.ok {
            (tokens::GLYPH_LEVEL_SUCCESS, tokens::NOTICE_SUCCESS)
        } else {
            (tokens::GLYPH_LEVEL_ERROR, tokens::ERROR)
        };
        let mut lines = vec![format!(
            "{} {}",
            palette.paint(token, palette.glyph(glyph)),
            self.headline
        )];
        let widest = self
            .facts
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(0);
        for (label, value) in &self.facts {
            let label = format!("{label:<widest$}");
            lines.push(format!(
                "  {}  {value}",
                palette.paint(tokens::TEXT_SECONDARY, &label)
            ));
        }
        if let Some(closing) = &self.closing {
            lines.push(palette.paint(tokens::TEXT_SECONDARY, closing));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env::fixed([("HOME", "/home/me".to_string())])
    }

    #[test]
    fn a_missing_configuration_says_where_it_looked_and_how_to_write_one() {
        let error = crate::config::Config::load(
            "/home/me/.config/dotsync.toml",
            crate::config::Direction::Push,
            &env(),
        )
        .unwrap_err();
        let lines = Outcome::config_error(&error, &env()).lines(&Palette::plain());
        assert_eq!(
            lines,
            [
                "x no configuration found",
                "  looked at  ~/.config/dotsync.toml",
                "  next       run `dotsync setup` to write a starter there",
                "stopped before reading a dotfile — nothing was changed",
            ]
        );
    }

    #[test]
    fn a_broken_configuration_names_each_file_read_and_marks_the_one_that_failed() {
        let error = ConfigError::key("'include' must be a string path").through(&[
            "/home/me/.config/dotsync.toml".to_string(),
            "/home/me/dotfiles/dotsync.toml".to_string(),
        ]);
        let lines = Outcome::config_error(&error, &env()).lines(&Palette::plain());
        assert_eq!(
            lines,
            [
                "x couldn't read the configuration",
                "  file     ~/.config/dotsync.toml",
                "  reads    ~/dotfiles/dotsync.toml  fails here",
                "  problem  'include' must be a string path",
                "stopped before reading a dotfile — nothing was changed",
            ]
        );
    }
}
