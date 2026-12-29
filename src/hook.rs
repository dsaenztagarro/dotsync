//! A mapping's hooks: commands run through the shell after its files change,
//! with `{files}`, `{src}` and `{dest}` filled in. A hook that fails is
//! reported and never stops the others or the run.

use std::process::Command;

use crate::mapping::Mapping;
use crate::paths;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub command: String,
    pub succeeded: bool,
    /// What the command wrote to standard error, trimmed.
    pub stderr: String,
}

/// Each hook of `mapping` as it would run for `changed`.
pub fn preview(mapping: &Mapping, changed: &[String]) -> Vec<String> {
    let files = changed
        .iter()
        .map(|file| shell_escape(&paths::sanitize_path(file, mapping.env())))
        .collect::<Vec<_>>()
        .join(" ");
    mapping
        .hooks()
        .iter()
        .map(|hook| {
            hook.replace("{files}", &files)
                .replace("{src}", mapping.src())
                .replace("{dest}", mapping.dest())
        })
        .collect()
}

pub fn execute(mapping: &Mapping, changed: &[String]) -> Vec<Outcome> {
    preview(mapping, changed)
        .into_iter()
        .map(|command| {
            let output = Command::new("sh").arg("-c").arg(&command).output();
            let (succeeded, stderr) = match output {
                Ok(output) => (
                    output.status.success(),
                    String::from_utf8_lossy(&output.stderr).trim().to_string(),
                ),
                Err(error) => (false, error.to_string()),
            };
            Outcome {
                command,
                succeeded,
                stderr,
            }
        })
        .collect()
}

/// Ruby's `Shellwords.escape`: every character outside the safe set takes a
/// backslash, a newline is quoted, and an empty string is `''`.
pub fn shell_escape(text: &str) -> String {
    if text.is_empty() {
        return "''".to_string();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' {
            out.push_str("'\n'");
        } else if c.is_ascii_alphanumeric() || "_-.,:+/@".contains(c) {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::Attributes;
    use crate::paths::Env;

    fn mapping(hooks: &[&str]) -> Mapping {
        Mapping::new(
            Attributes {
                src: "/s".to_string(),
                dest: "/d".to_string(),
                hooks: hooks.iter().map(|hook| hook.to_string()).collect(),
                ..Attributes::default()
            },
            &Env::fixed([("HOME", "/home/u")]),
        )
    }

    #[test]
    fn a_hook_names_its_files_escaped_for_the_shell_and_both_roots() {
        let commands = preview(
            &mapping(&["sign {files}", "sync {src} {dest}"]),
            &["/d/my file".to_string(), "/d/plain".to_string()],
        );
        assert_eq!(commands, ["sign /d/my\\ file /d/plain", "sync /s /d"]);
    }

    #[test]
    fn a_failed_hook_reports_its_error_output_and_the_next_still_runs() {
        let outcomes = execute(&mapping(&["echo broke >&2; exit 3", "true"]), &[]);
        assert!(!outcomes[0].succeeded);
        assert_eq!(outcomes[0].stderr, "broke");
        assert!(outcomes[1].succeeded);
    }
}
