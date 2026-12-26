//! What a verb leaves on a terminal when it has no list to show: a headline
//! behind the level's glyph, the facts as labelled rows, and one closing line
//! saying what was and was not changed. A pipe gets the plain lines the
//! earlier versions printed instead, which stay a contract.

use crate::error::{ConfigError, ConfigErrorKind, SetupError};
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
            let looked = error.file.as_deref().unwrap_or_default();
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
        let rest: Vec<&str> = lines.filter(|line| !line.trim().is_empty()).collect();
        let texts: Vec<(String, String)> = error
            .chain
            .iter()
            .filter_map(|file| Some((file.clone(), std::fs::read_to_string(file).ok()?)))
            .collect();
        let found = excerpt(&error.message, &texts);
        let failing = found
            .as_ref()
            .map(|excerpt| excerpt.file.as_str())
            .or(error.chain.last().map(String::as_str));
        // A first file that names a source is a pointer, and the next file is
        // the configuration it points at; every later one is an include.
        let pointed = error.chain.len() > 1
            && texts.iter().any(|(file, text)| {
                file == &error.chain[0] && key_line(text, "source", 0).is_some()
            });
        let mut facts: Vec<(&'static str, String)> = error
            .chain
            .iter()
            .enumerate()
            .map(|(at, file)| {
                let label = match (at, pointed) {
                    (0, true) => "pointer",
                    (1, true) => "source",
                    (0, false) => "file",
                    _ => "include",
                };
                let mark = if Some(file.as_str()) == failing {
                    "  fails here"
                } else {
                    ""
                };
                (label, format!("{}{mark}", paths::tilde(file, env)))
            })
            .collect();
        let (mapping, problem) = problem_of(&first, rest.last().copied());
        if let Some(mapping) = mapping {
            facts.push(("mapping", mapping));
        }
        // The fix names the valid keys, so the problem does not repeat them.
        let problem = match (&found, problem.split_once(". Valid keys are: ")) {
            (Some(_), Some((what, _))) => what.to_string(),
            _ => problem,
        };
        facts.push(("problem", problem));
        match found {
            Some(excerpt) => {
                facts.extend(excerpt.rows().into_iter().map(|row| ("", row)));
                if let Some(fix) = excerpt.fix {
                    facts.push(("fix", fix));
                }
            }
            None => facts.extend(rest.iter().map(|line| ("", line.to_string()))),
        }
        Outcome {
            ok: false,
            headline: "couldn't read the configuration".to_string(),
            facts,
            closing: Some(UNCHANGED.to_string()),
        }
    }

    /// Why `setup` wrote nothing, and the way past it.
    pub fn setup_error(error: &SetupError, env: &Env) -> Outcome {
        let refused = |headline: &str, facts: Vec<(&'static str, String)>, closing: &str| Outcome {
            ok: false,
            headline: headline.to_string(),
            facts,
            closing: Some(closing.to_string()),
        };
        let unwritable = |headline: &str, label: &'static str, path: &str, cause: &str| {
            refused(
                headline,
                vec![
                    (label, paths::tilde(path, env)),
                    ("cause", cause.to_string()),
                    ("next", "pass `-c` a path you can write".to_string()),
                ],
                "nothing was changed",
            )
        };
        match error {
            SetupError::Exists(file) => refused(
                "a configuration already exists",
                vec![
                    ("file", paths::tilde(file, env)),
                    (
                        "next",
                        "remove it first, or pass `-c` to write elsewhere".to_string(),
                    ),
                ],
                "it was left as it was — nothing was changed",
            ),
            SetupError::SourceMissing(source) => refused(
                "source file not found",
                vec![
                    ("source", paths::tilde(source, env)),
                    (
                        "next",
                        "check the path, then run `dotsync setup --source` again".to_string(),
                    ),
                ],
                "no pointer was written — nothing was changed",
            ),
            SetupError::Directory { path, cause } => unwritable(
                "couldn't create the config directory",
                "directory",
                path,
                cause,
            ),
            SetupError::Write { path, cause } => {
                unwritable("couldn't write the config file", "file", path, cause)
            }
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

/// The problem in a person's words: which mapping it is in, when the message
/// names one, and what is wrong, without the prefixes the plain lines carry.
/// A file that is not valid TOML is described by the parser's last line.
fn problem_of(first: &str, parser_note: Option<&str>) -> (Option<String>, String) {
    if first.contains("TOML parse error") {
        return (
            None,
            parser_note
                .unwrap_or("the file is not valid TOML")
                .to_string(),
        );
    }
    if let Some(rest) = first.strip_prefix("Configuration error in ")
        && let Some((context, problem)) = rest.split_once(": ")
    {
        return (Some(context.to_string()), problem.to_string());
    }
    (
        None,
        first
            .strip_prefix("Configuration error: ")
            .unwrap_or(first)
            .to_string(),
    )
}

/// The lines of a file an error is about, with the span to point at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub file: String,
    /// One-based line numbers with their text, the pointed line among them.
    pub lines: Vec<(usize, String)>,
    pub line: usize,
    /// Zero-based column and length of the span on `line`.
    pub column: usize,
    pub length: usize,
    pub note: String,
    pub fix: Option<String>,
}

impl Excerpt {
    fn at(
        file: &str,
        text: &str,
        line: usize,
        column: usize,
        length: usize,
        note: &str,
    ) -> Excerpt {
        let all: Vec<&str> = text.lines().collect();
        let from = line.saturating_sub(1).max(1);
        let to = (line + 1).min(all.len());
        Excerpt {
            file: file.to_string(),
            lines: (from..=to)
                .map(|number| (number, all[number - 1].to_string()))
                .filter(|(number, text)| *number == line || !text.trim().is_empty())
                .collect(),
            line,
            column,
            length: length.max(1),
            note: note.to_string(),
            fix: None,
        }
    }

    fn fix(mut self, fix: impl Into<String>) -> Excerpt {
        self.fix = Some(fix.into());
        self
    }

    /// The numbered lines, the caret row under the pointed one.
    pub fn rows(&self) -> Vec<String> {
        let gutter = self
            .lines
            .iter()
            .map(|(number, _)| number.to_string().len())
            .max()
            .unwrap_or(1);
        let mut rows = Vec::new();
        for (number, text) in &self.lines {
            rows.push(format!("{number:>gutter$} │ {text}"));
            if *number == self.line {
                rows.push(format!(
                    "{:>gutter$} │ {}{} {}",
                    "",
                    " ".repeat(self.column),
                    "^".repeat(self.length),
                    self.note
                ));
            }
        }
        rows
    }
}

/// The first line of `text` that assigns `key`, or opens a table named it:
/// its one-based number and the key's column.
fn key_line(text: &str, key: &str, after: usize) -> Option<(usize, usize)> {
    text.lines().enumerate().skip(after).find_map(|(at, line)| {
        let trimmed = line.trim_start();
        let column = line.len() - trimmed.len();
        let assigns = trimmed
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='));
        let opens = trimmed.starts_with('[')
            && trimmed
                .trim_matches(|c| c == '[' || c == ']' || c == ' ')
                .rsplit('.')
                .next()
                == Some(key);
        (assigns || opens).then_some((at + 1, column + usize::from(opens && !assigns)))
    })
}

/// The one-based line of the `nth` header `[[name]]` in `text`.
fn header_line(text: &str, name: &str, nth: usize) -> Option<usize> {
    let header = format!("[[{name}]]");
    text.lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == header)
        .nth(nth.checked_sub(1)?)
        .map(|(at, _)| at + 1)
}

/// The header a mapping's context names: `sync.mappings #2` is the second
/// `[[sync.mappings]]`, `push mapping #3` the third `[[push.mappings]]`.
fn context_header(context: &str) -> Option<(String, usize)> {
    let (name, nth) = context.split_once(" #")?;
    let name = match name.strip_suffix(" mapping") {
        Some(section) => format!("{section}.mappings"),
        None => name.to_string(),
    };
    Some((name, nth.trim().parse().ok()?))
}

/// The names a message quotes, in order.
fn quoted(message: &str) -> Vec<&str> {
    message.split('\'').skip(1).step_by(2).collect()
}

/// Where in the files read an error points, when its message says enough to
/// find the line without guessing. `files` is each file's path and text, in
/// the order they were read; the last one that holds the line wins.
pub fn excerpt(message: &str, files: &[(String, String)]) -> Option<Excerpt> {
    let first = message.lines().next()?.trim_start_matches("Config Error: ");
    let assigned = |key: &str, note: &str| {
        files.iter().rev().find_map(|(file, text)| {
            let (line, column) = key_line(text, key, 0)?;
            Some(Excerpt::at(file, text, line, column, key.len(), note))
        })
    };

    if let Some(at) = first.find("TOML parse error at line ") {
        let mut numbers = first[at..]
            .split(|c: char| !c.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<usize>().ok());
        let (line, column) = (numbers.next()??, numbers.next()??);
        let note = message.lines().last().unwrap_or_default().trim();
        let (file, text) = files.last()?;
        return Some(Excerpt::at(
            file,
            text,
            line,
            column.saturating_sub(1),
            1,
            note,
        ));
    }

    if first.starts_with("Source file not found") {
        return assigned("source", "this path resolves to no file").map(|found| {
            found.fix("write the path absolute: a scheduled run has no shell profile")
        });
    }
    if first.starts_with("Included file not found") {
        return assigned("include", "this path resolves to no file")
            .map(|found| found.fix("write it relative to this file's folder, or absolute"));
    }
    if first.starts_with("'source' must be") {
        return assigned("source", "not one quoted path")
            .map(|found| found.fix("write one quoted path: source = \"…\""));
    }
    if first.starts_with("'source' cannot be combined") {
        return assigned("source", "a pointer holds this key alone")
            .map(|found| found.fix("move every other key into the file it points at"));
    }
    if first.starts_with("'include' must be") {
        return assigned("include", "not a quoted path or a list of them")
            .map(|found| found.fix("write include = \"base.toml\", or a list of such paths"));
    }
    if first.starts_with("Chained sources") {
        return assigned("source", "a second source").map(|found| {
            found.fix("point the first file straight at the one holding the mappings")
        });
    }
    if first.starts_with("Chained includes") {
        return assigned("include", "an include inside an included file")
            .map(|found| found.fix("merge that file into the one including it"));
    }

    let (mapping, problem) = problem_of(first, None);
    let names = quoted(&problem);
    let valid = problem
        .split_once("Valid keys are: ")
        .map(|(_, keys)| format!("use one of: {keys}"));
    if let Some(context) = mapping {
        let (header, nth) = context_header(&context)?;
        // A position counted across merged files cannot be found in one of
        // them, so the header is looked for only where one file holds them all.
        let holders: Vec<&(String, String)> = files
            .iter()
            .filter(|(_, text)| header_line(text, &header, 1).is_some())
            .collect();
        let [(file, text)] = holders.as_slice() else {
            return None;
        };
        let top = header_line(text, &header, nth)?;
        let end = text
            .lines()
            .enumerate()
            .skip(top)
            .find(|(_, line)| line.trim_start().starts_with('['))
            .map_or(usize::MAX, |(at, _)| at);
        let wrong = problem.contains("Unknown key") || problem.contains("nvalid");
        let key = wrong
            .then(|| {
                problem
                    .split_once("key(s): ")
                    .and_then(|(_, keys)| keys.split([',', '.']).next())
                    .map(str::trim)
            })
            .flatten();
        let found = match key.and_then(|key| {
            key_line(text, key, top)
                .filter(|(line, _)| *line <= end)
                .map(|(line, column)| (line, column, key.len()))
        }) {
            Some((line, column, length)) => {
                Excerpt::at(file, text, line, column, length, "not a key here")
            }
            None => Excerpt::at(file, text, top, 0, header.len() + 4, "this mapping"),
        };
        return Some(match valid {
            Some(valid) => found.fix(valid),
            None if names.len() >= 2 => {
                found.fix(format!("give it both '{}' and '{}'", names[0], names[1]))
            }
            None => found,
        });
    }
    if problem.starts_with("Unknown") {
        let key = names.first().copied()?.to_string();
        let found = assigned(&key, "not a key")?;
        return Some(match valid {
            Some(valid) => found.fix(valid),
            None => found,
        });
    }
    None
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
                "  include  ~/dotfiles/dotsync.toml  fails here",
                "  problem  'include' must be a string path",
                "stopped before reading a dotfile — nothing was changed",
            ]
        );
    }

    #[test]
    fn a_first_file_that_names_a_source_is_called_the_pointer_and_the_next_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
        std::fs::write(
            at("pointer.toml"),
            format!("source = \"{}\"\n", at("real.toml")),
        )
        .unwrap();
        std::fs::write(at("real.toml"), "colour = 1\n").unwrap();
        let error = ConfigError::key("Unknown key 'colour'. Valid keys are: sync")
            .through(&[at("pointer.toml"), at("real.toml")]);
        let lines = Outcome::config_error(&error, &env()).lines(&Palette::plain());
        assert!(lines[1].starts_with("  pointer  "), "{lines:?}");
        assert!(
            lines[2].starts_with("  source   ") && lines[2].ends_with("fails here"),
            "{lines:?}"
        );
        assert_eq!(lines[3], "  problem  Unknown key 'colour'");
        assert_eq!(lines[4], "           1 │ colour = 1");
        assert_eq!(lines[6], "  fix      use one of: sync");
    }

    fn file(text: &str) -> Vec<(String, String)> {
        vec![("/c.toml".to_string(), text.to_string())]
    }

    #[test]
    fn a_file_that_is_not_toml_is_pointed_at_where_the_parser_stopped() {
        let text = "[[sync.mappings]]\nlocal = \"$HOME/x\nremote = \"y\"\n";
        let message = text.parse::<toml::Table>().unwrap_err().to_string();
        let found = excerpt(
            &format!("Config Error: failed to parse /c.toml: {message}"),
            &file(text),
        )
        .expect("the parser names a line");
        assert_eq!(found.line, 2);
        let rows = found.rows();
        assert_eq!(rows[0], "1 │ [[sync.mappings]]");
        assert_eq!(rows[1], "2 │ local = \"$HOME/x");
        assert!(rows[2].starts_with("  │                 ^ "), "{rows:?}");
    }

    #[test]
    fn a_mapping_missing_a_side_is_pointed_at_by_its_header_with_the_fix_named() {
        let text = "[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n\n[[sync.mappings]]\nlocal = \"c\"\n";
        let found = excerpt(
            "Config Error: Configuration error in sync.mappings #2: Each mapping must have 'local' and 'remote' keys.",
            &file(text),
        )
        .expect("the second header");
        assert_eq!(found.line, 5);
        assert_eq!(
            found.fix.as_deref(),
            Some("give it both 'local' and 'remote'")
        );
        assert_eq!(
            found.rows(),
            [
                "5 │ [[sync.mappings]]",
                "  │ ^^^^^^^^^^^^^^^^^ this mapping",
                "6 │ local = \"c\"",
            ]
        );
    }

    #[test]
    fn a_key_a_mapping_does_not_have_is_pointed_at_inside_that_mapping() {
        let text = "[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n\n[[sync.mappings]]\nlocal = \"c\"\nremote = \"d\"\nremot = \"e\"\n";
        let found = excerpt(
            "Config Error: Configuration error in sync.mappings #2: Unknown key(s): remot. Valid keys are: local, remote",
            &file(text),
        )
        .expect("the key's line");
        assert_eq!((found.line, found.column, found.length), (8, 0, 5));
        assert_eq!(found.fix.as_deref(), Some("use one of: local, remote"));
    }

    #[test]
    fn a_position_counted_across_two_files_is_not_guessed_at() {
        let files = vec![
            (
                "/a.toml".to_string(),
                "[[sync.mappings]]\nlocal = \"a\"\n".to_string(),
            ),
            (
                "/b.toml".to_string(),
                "[[sync.mappings]]\nlocal = \"b\"\n".to_string(),
            ),
        ];
        assert_eq!(
            excerpt(
                "Config Error: Configuration error in sync.mappings #2: Each mapping must have 'local' and 'remote' keys.",
                &files
            ),
            None
        );
    }

    #[test]
    fn a_pointer_to_a_file_that_is_not_there_is_pointed_at_its_source_line() {
        let found = excerpt(
            "Config Error: Source file not found: /dotsync.toml",
            &file("# pointer\nsource = \"$DOTFILES/dotsync.toml\"\n"),
        )
        .expect("the source line");
        assert_eq!((found.line, found.column, found.length), (2, 0, 6));
        assert!(found.fix.is_some());
    }
}
