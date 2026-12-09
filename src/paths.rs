//! Path handling: `$VAR` and `~` expansion, lexical cleaning, and the macOS
//! `/tmp` translation. Mappings, filters and the diff engine all compare the
//! strings these functions produce, so their results are a contract with the
//! Ruby original: `$(\w+)` only (never `${VAR}`), no symlink resolution.

use std::collections::BTreeMap;

/// Where a `$VAR` gets its value: the process environment, then the
/// configuration's `[vars]` table, then the XDG default for the five base
/// directories. A variable none of them defines is unset, and a mapping that
/// names one is invalid rather than silently rooted at `/`.
#[derive(Debug, Clone, Default)]
pub struct Env {
    process: bool,
    fixed: BTreeMap<String, String>,
    vars: BTreeMap<String, String>,
}

const XDG_DEFAULTS: &[(&str, &str)] = &[
    ("XDG_CONFIG_HOME", "~/.config"),
    ("XDG_DATA_HOME", "~/.local/share"),
    ("XDG_CACHE_HOME", "~/.cache"),
    ("XDG_STATE_HOME", "~/.local/state"),
    ("XDG_BIN_HOME", "~/.local/bin"),
];

impl Env {
    /// Reads the real process environment.
    pub fn process() -> Env {
        Env {
            process: true,
            ..Env::default()
        }
    }

    /// Reads only `pairs`, never the process: for tests and for any caller
    /// that must not depend on the machine it runs on.
    pub fn fixed<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Env {
        Env {
            process: false,
            fixed: pairs
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            vars: BTreeMap::new(),
        }
    }

    /// The same environment with the configuration's `[vars]` as fallbacks.
    /// A value may name `~` and variables the environment already defines.
    pub fn with_vars(mut self, vars: BTreeMap<String, String>) -> Env {
        let resolved = vars
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    expand_path(&expand_env_vars(value, &self), &self),
                )
            })
            .collect();
        self.vars = resolved;
        self
    }

    fn raw(&self, name: &str) -> Option<String> {
        let value = if self.process {
            std::env::var(name).ok()
        } else {
            self.fixed.get(name).cloned()
        };
        value.filter(|value| !value.is_empty())
    }

    /// The value of `name`, or `None` when nothing defines it.
    pub fn get(&self, name: &str) -> Option<String> {
        if let Some(value) = self.raw(name) {
            return Some(value);
        }
        if let Some(value) = self.vars.get(name) {
            return Some(value.clone());
        }
        XDG_DEFAULTS
            .iter()
            .find(|(default, _)| *default == name)
            .and_then(|(_, path)| self.home().map(|home| format!("{home}{}", &path[1..])))
    }

    pub fn home(&self) -> Option<String> {
        self.raw("HOME")
    }

    /// Where a variable's value comes from, for the Config view.
    pub fn origin(&self, name: &str) -> VarOrigin {
        if self.raw(name).is_some() {
            VarOrigin::Environment
        } else if self.vars.contains_key(name) {
            VarOrigin::Config
        } else if self.get(name).is_some() {
            VarOrigin::Default
        } else {
            VarOrigin::Unset
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarOrigin {
    Environment,
    Config,
    Default,
    Unset,
}

/// The `[start, end)` byte range of every `$NAME` segment, `$` included.
pub fn env_var_spans(path: &str) -> Vec<(usize, usize)> {
    let bytes = path.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut end = i + 1;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end > i + 1 {
                spans.push((i, end));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    spans
}

/// The name of every `$NAME` segment, in order, duplicates included.
pub fn extract_env_vars(path: &str) -> Vec<String> {
    env_var_spans(path)
        .into_iter()
        .map(|(start, end)| path[start + 1..end].to_string())
        .collect()
}

/// Each `$NAME` replaced by its value; an unset one by nothing.
pub fn expand_env_vars(path: &str, env: &Env) -> String {
    let mut out = String::with_capacity(path.len());
    let mut last = 0;
    for (start, end) in env_var_spans(path) {
        out.push_str(&path[last..start]);
        out.push_str(&env.get(&path[start + 1..end]).unwrap_or_default());
        last = end;
    }
    out.push_str(&path[last..]);
    out
}

/// The variables `path` names that nothing defines.
pub fn unset_vars(path: &str, env: &Env) -> Vec<String> {
    extract_env_vars(path)
        .into_iter()
        .filter(|name| env.get(name).is_none())
        .collect()
}

/// Each `$NAME` wrapped in the classic renderer's 256-colour escape.
pub fn colorize_env_vars(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut last = 0;
    for (start, end) in env_var_spans(path) {
        out.push_str(&path[last..start]);
        out.push_str("\x1b[38;5;104m");
        out.push_str(&path[start..end]);
        out.push_str("\x1b[0m");
        last = end;
    }
    out.push_str(&path[last..]);
    out
}

/// Lexical cleaning: `.` and empty components dropped, `..` resolved, no
/// trailing separator. Symlinks are never resolved.
pub fn clean(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let rooted = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !rooted {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    match (rooted, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_string(),
        (false, false) => joined,
    }
}

/// `base` and `rel` joined and cleaned; an empty side is ignored.
pub fn join(base: &str, rel: &str) -> String {
    match (base.is_empty(), rel.is_empty()) {
        (true, true) => String::new(),
        (true, false) => clean(rel),
        (false, true) => clean(base),
        (false, false) => clean(&format!("{base}/{rel}")),
    }
}

pub fn dir_name(path: &str) -> String {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) => "/".to_string(),
        Some(at) => path[..at].to_string(),
        None => ".".to_string(),
    }
}

pub fn base_name(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(at) => trimmed[at + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// A leading `~` expanded, a relative path resolved against the working
/// directory, and the result cleaned. `~user` is left as written.
pub fn expand_path(path: &str, env: &Env) -> String {
    let expanded = match (path, env.home()) {
        ("~", Some(home)) => home,
        (p, Some(home)) if p.starts_with("~/") => format!("{home}/{}", &p[2..]),
        (p, _) => p.to_string(),
    };
    if expanded.starts_with('/') {
        return clean(&expanded);
    }
    match std::env::current_dir() {
        Ok(cwd) => clean(&format!("{}/{expanded}", cwd.to_string_lossy())),
        Err(_) => clean(&expanded),
    }
}

/// `/tmp` is a symlink to `/private/tmp` on macOS, and file events name the
/// real path. The prefix test is the Ruby original's `start_with?`, so
/// `/tmpfoo` is rewritten too.
pub fn translate_tmp_path(path: &str) -> String {
    if cfg!(target_os = "macos") && path.starts_with("/tmp") {
        return path.replacen("/tmp", "/private/tmp", 1);
    }
    path.to_string()
}

/// The path a mapping compares and writes: variables, `~`, cleaning, `/tmp`.
pub fn sanitize_path(path: &str, env: &Env) -> String {
    translate_tmp_path(&expand_path(&expand_env_vars(path, env), env))
}

/// Whether `parent` is `child` or one of its ancestors, both already absolute
/// and clean.
pub fn is_parent_or_same(parent: &str, child: &str) -> bool {
    parent == child || child.starts_with(&format!("{}/", parent.trim_end_matches('/')))
}

/// `path` with the home directory written as `~`, for display.
pub fn tilde(path: &str, env: &Env) -> String {
    match env.home() {
        Some(home) if path == home => "~".to_string(),
        Some(home) if path.starts_with(&format!("{home}/")) => format!("~{}", &path[home.len()..]),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env::fixed([("HOME", "/home/u"), ("MIRROR", "/repo"), ("EMPTY", "")])
    }

    #[test]
    fn a_variable_is_a_dollar_and_word_characters_never_the_braced_form() {
        assert_eq!(extract_env_vars("$A/b/$B_C/${D}"), ["A", "B_C"]);
        assert_eq!(env_var_spans("x$A/y"), [(1, 3)]);
    }

    #[test]
    fn an_unset_variable_expands_to_nothing_and_is_reported_unset() {
        assert_eq!(expand_env_vars("$MIRROR/a/$NOPE/b", &env()), "/repo/a//b");
        assert_eq!(
            unset_vars("$MIRROR/$NOPE/$EMPTY", &env()),
            ["NOPE", "EMPTY"]
        );
    }

    #[test]
    fn an_xdg_base_directory_the_environment_lacks_takes_its_default() {
        assert_eq!(
            env().get("XDG_CONFIG_HOME").as_deref(),
            Some("/home/u/.config")
        );
        assert_eq!(
            env().get("XDG_BIN_HOME").as_deref(),
            Some("/home/u/.local/bin")
        );
        assert_eq!(env().origin("XDG_CONFIG_HOME"), VarOrigin::Default);
    }

    #[test]
    fn the_environment_outranks_the_configurations_vars() {
        let env = env().with_vars(BTreeMap::from([
            ("MIRROR".to_string(), "/elsewhere".to_string()),
            ("DOTS".to_string(), "~/dots/$MIRROR".to_string()),
        ]));
        assert_eq!(env.get("MIRROR").as_deref(), Some("/repo"));
        assert_eq!(env.get("DOTS").as_deref(), Some("/home/u/dots/repo"));
        assert_eq!(env.origin("DOTS"), VarOrigin::Config);
    }

    #[test]
    fn cleaning_is_lexical() {
        assert_eq!(clean("/a//b/./c/../d/"), "/a/b/d");
        assert_eq!(clean("/.."), "/");
        assert_eq!(clean("a/../../b"), "../b");
        assert_eq!(join("/a", "b/../c"), "/a/c");
        assert_eq!(join("/a", ""), "/a");
    }

    #[test]
    fn a_tilde_expands_to_home_and_the_result_is_absolute() {
        assert_eq!(expand_path("~", &env()), "/home/u");
        assert_eq!(expand_path("~/x/../y", &env()), "/home/u/y");
        assert!(expand_path("rel", &env()).starts_with('/'));
    }

    #[test]
    fn a_parent_test_respects_component_boundaries() {
        assert!(is_parent_or_same("/a/b", "/a/b"));
        assert!(is_parent_or_same("/a/b", "/a/b/c"));
        assert!(!is_parent_or_same("/a/b", "/a/bc"));
    }

    #[test]
    fn only_the_variable_segments_are_colourised() {
        assert_eq!(colorize_env_vars("$A/b"), "\x1b[38;5;104m$A\x1b[0m/b");
    }

    #[test]
    fn dir_and_base_names_split_at_the_last_separator() {
        assert_eq!(dir_name("/a/b/c"), "/a/b");
        assert_eq!(dir_name("/a"), "/");
        assert_eq!(base_name("/a/b/c"), "c");
    }
}
