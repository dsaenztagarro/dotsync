//! `dotsync setup`: a starter configuration, or a pointer at one that already
//! lives in a dotfiles repository. It never replaces a file that exists.

use std::fs;

use crate::error::SetupError;
use crate::fsutil::exists;
use crate::paths::{self, Env};

const STARTER: &str = r#"# dotsync configuration
# See https://github.com/dsaenztagarro/dotsync for the full reference.

# Where the mirror (your dotfiles repository) lives. A variable the
# environment already exports wins over the value written here, so a run
# started by a scheduler, which has no shell profile, still finds the mirror.
[vars]
XDG_CONFIG_HOME_MIRROR = "~/Code/dotfiles/xdg_config"

# Two-way mappings: "dotsync push" copies local -> remote, "dotsync pull"
# copies remote -> local, and "dotsync" shows where the two disagree.
[[sync.mappings]]
local  = "$XDG_CONFIG_HOME/nvim"
remote = "$XDG_CONFIG_HOME_MIRROR/nvim"

# Shorthand for $XDG_CONFIG_HOME/<path> <-> $XDG_CONFIG_HOME_MIRROR/<path>.
# `as` names the file differently in the mirror, for one file per machine.
# [[sync.xdg_config]]
# path = "alacritty"
# force = true
#
# [[sync.xdg_config]]
# path = "mise/conf.d/machine.toml"
# as   = "mise/conf.d/laptop.toml"

# Optional: the glyph set the screens draw (ascii, unicode or nerd), and
# overrides for single glyphs and the three change colours (xterm-256).
# [ui]
# glyphs = "nerd"
# [icons]
# force = "!"
# [colors]
# diff_additions = 34
"#;

fn pointer(source: &str) -> String {
    format!(
        "# dotsync configuration pointer\n\
         # The real configuration lives in the dotfiles repository and is read from\n\
         # there, so an edit governs the very next run. Keep this file as-is.\n\
         source = \"{source}\"\n"
    )
}

pub fn write_default(path: &str, env: &Env) -> Result<String, SetupError> {
    write(path, STARTER, env)
}

/// The source is written absolute: a run started by a scheduler inherits no
/// shell profile, so a `$VAR` in a pointer would resolve somewhere else.
pub fn write_source_pointer(path: &str, source: &str, env: &Env) -> Result<String, SetupError> {
    let absolute = paths::expand_path(&paths::expand_env_vars(source, env), env);
    if !exists(&absolute) {
        return Err(SetupError::SourceMissing(absolute));
    }
    write(path, &pointer(&absolute), env)
}

fn write(path: &str, content: &str, env: &Env) -> Result<String, SetupError> {
    let absolute = paths::expand_path(path, env);
    if exists(&absolute) {
        return Err(SetupError::Exists(absolute));
    }
    let directory = paths::dir_name(&absolute);
    fs::create_dir_all(&directory).map_err(|error| SetupError::Directory {
        path: directory.clone(),
        cause: error.to_string(),
    })?;
    fs::write(&absolute, content).map_err(|error| SetupError::Write {
        path: absolute.clone(),
        cause: error.to_string(),
    })?;
    Ok(absolute)
}
