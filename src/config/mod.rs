//! The configuration for one direction: loaded, resolved, validated, and
//! turned into the list of mappings a run acts on.

mod resolve;
mod selfref;
mod setup;

use std::collections::BTreeMap;

use cli_ui::GlyphForm;
use toml::{Table, Value};

use crate::error::ConfigError;
use crate::fsutil::exists;
use crate::mapping::{Attributes, Mapping};
use crate::paths::{self, Env};

pub use resolve::{Provenance, deep_merge};
pub use selfref::{Role, SelfReference, self_references};
pub use setup::{write_default, write_source_pointer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Machine to mirror.
    Push,
    /// Mirror to machine.
    Pull,
}

impl Direction {
    pub fn word(self) -> &'static str {
        match self {
            Direction::Push => "push",
            Direction::Pull => "pull",
        }
    }

    pub fn reversed(self) -> Direction {
        match self {
            Direction::Push => Direction::Pull,
            Direction::Pull => Direction::Push,
        }
    }

    fn hook_key(self) -> &'static str {
        match self {
            Direction::Push => "post_push",
            Direction::Pull => "post_pull",
        }
    }
}

/// The `[sync]` shorthands, in the order their mappings are listed: the name,
/// the machine-side base and the mirror-side base.
const SHORTHANDS: &[(&str, &str, &str)] = &[
    ("home", "$HOME", "$HOME_MIRROR"),
    ("xdg_config", "$XDG_CONFIG_HOME", "$XDG_CONFIG_HOME_MIRROR"),
    ("xdg_data", "$XDG_DATA_HOME", "$XDG_DATA_HOME_MIRROR"),
    ("xdg_cache", "$XDG_CACHE_HOME", "$XDG_CACHE_HOME_MIRROR"),
    ("xdg_bin", "$XDG_BIN_HOME", "$XDG_BIN_HOME_MIRROR"),
];

const TOP_LEVEL_KEYS: &[&str] = &[
    "vars", "push", "pull", "watch", "sync", "colors", "icons", "ui",
];
const SECTION_MAPPING_KEYS: &[&str] = &["src", "dest", "force", "ignore", "only", "hooks"];
const SYNC_MAPPING_KEYS: &[&str] = &["local", "remote", "force", "ignore", "only", "hooks"];
const SHORTHAND_KEYS: &[&str] = &["path", "as", "force", "ignore", "only", "hooks"];
const HOOK_KEYS: &[&str] = &["post_sync", "post_push", "post_pull"];

#[derive(Debug, Clone)]
pub struct Config {
    raw: Table,
    direction: Direction,
    section: &'static str,
    provenance: Provenance,
    env: Env,
    glyphs: Option<GlyphForm>,
}

/// `$DOTSYNC_CONFIG`, or the default path.
pub fn default_path(env: &Env) -> String {
    env.get("DOTSYNC_CONFIG")
        .unwrap_or_else(|| "~/.config/dotsync.toml".to_string())
}

impl Config {
    pub fn load(path: &str, direction: Direction, env: &Env) -> Result<Config, ConfigError> {
        Config::load_section(path, direction, direction.word(), env)
    }

    /// Watch copies machine to mirror, and reads `[watch]` where a push reads
    /// `[push]`.
    pub fn load_watch(path: &str, env: &Env) -> Result<Config, ConfigError> {
        Config::load_section(path, Direction::Push, "watch", env)
    }

    fn load_section(
        path: &str,
        direction: Direction,
        section: &'static str,
        env: &Env,
    ) -> Result<Config, ConfigError> {
        let absolute = paths::expand_path(path, env);
        if !exists(&absolute) {
            return Err(resolve::missing(&absolute));
        }
        let (raw, provenance) = resolve::resolve(&absolute, env)?;
        let chain = provenance.files();
        let vars = read_vars(&raw).map_err(|error| error.through(&chain))?;
        let glyphs = read_glyphs(&raw).map_err(|error| error.through(&chain))?;
        let config = Config {
            raw,
            direction,
            section,
            provenance,
            env: env.clone().with_vars(vars),
            glyphs,
        };
        config.validate().map_err(|error| error.through(&chain))?;
        Ok(config)
    }

    pub fn raw(&self) -> &Table {
        &self.raw
    }
    pub fn direction(&self) -> Direction {
        self.direction
    }
    pub fn provenance(&self) -> &Provenance {
        &self.provenance
    }
    pub fn effective_path(&self) -> &str {
        self.provenance.effective_path()
    }
    /// The glyph form `[ui] glyphs` declares; none when it is absent.
    pub fn glyphs(&self) -> Option<GlyphForm> {
        self.glyphs
    }
    /// The environment the mappings resolve against, `[vars]` included.
    pub fn env(&self) -> &Env {
        &self.env
    }

    /// The direction's own mappings first, then the two-way ones.
    pub fn mappings(&self) -> Vec<Mapping> {
        let mut mappings = self.section_mappings();
        mappings.extend(self.sync_mappings(self.direction));
        mappings
    }

    /// Every two-way mapping, machine side as its source: the pairs whose two
    /// ends can drift apart.
    pub fn two_way(&self) -> Vec<Mapping> {
        self.sync_mappings(Direction::Push)
    }

    /// How many of [`Config::mappings`] are the direction's own, one-way.
    pub fn section_len(&self) -> usize {
        self.section_mappings().len()
    }

    fn section_mappings(&self) -> Vec<Mapping> {
        tables(self.raw.get(self.section).and_then(|s| s.get("mappings")))
            .into_iter()
            .map(|entry| {
                Mapping::new(
                    Attributes {
                        src: string(entry, "src"),
                        dest: string(entry, "dest"),
                        hooks: strings(
                            entry
                                .get("hooks")
                                .and_then(|h| h.get(self.direction.hook_key())),
                        ),
                        ..shared(entry, self.direction)
                    },
                    &self.env,
                )
            })
            .collect()
    }

    /// The two-way mappings oriented for `direction`, whichever direction
    /// this configuration was loaded for.
    pub fn sync_mappings(&self, direction: Direction) -> Vec<Mapping> {
        let Some(Value::Table(sync)) = self.raw.get("sync") else {
            return Vec::new();
        };
        let orient = |local: String, remote: String| match direction {
            Direction::Push => (local, remote),
            Direction::Pull => (remote, local),
        };
        let hooks = |entry: &Table| {
            let mut hooks = strings(entry.get("hooks").and_then(|h| h.get("post_sync")));
            hooks.extend(strings(
                entry.get("hooks").and_then(|h| h.get(direction.hook_key())),
            ));
            hooks
        };

        let mut mappings = Vec::new();
        for entry in tables(sync.get("mappings")) {
            let (src, dest) = orient(string(entry, "local"), string(entry, "remote"));
            mappings.push(Mapping::new(
                Attributes {
                    src,
                    dest,
                    hooks: hooks(entry),
                    ..shared(entry, direction)
                },
                &self.env,
            ));
        }
        for (name, local_base, remote_base) in SHORTHANDS {
            for entry in tables(sync.get(*name)) {
                let path = string(entry, "path");
                let remote_path = match entry.get("as") {
                    Some(Value::String(renamed)) => renamed.clone(),
                    _ => path.clone(),
                };
                let (src, dest) = orient(
                    paths::join(local_base, &path),
                    paths::join(remote_base, &remote_path),
                );
                mappings.push(Mapping::new(
                    Attributes {
                        src,
                        dest,
                        hooks: hooks(entry),
                        sync_type: Some(name.to_string()),
                        ..shared(entry, direction)
                    },
                    &self.env,
                ));
            }
        }
        mappings
    }

    fn data_home(&self) -> String {
        self.env
            .get("XDG_DATA_HOME")
            .map(|path| paths::expand_path(&path, &self.env))
            .unwrap_or_else(|| "/tmp".to_string())
    }

    /// Where a pull keeps its timestamped backups.
    pub fn backups_root(&self) -> String {
        paths::join(&self.data_home(), "dotsync/backups")
    }

    /// Where a pull keeps the manifest of what an `only` mapping placed.
    pub fn manifests_root(&self) -> String {
        paths::join(&self.data_home(), "dotsync/manifests")
    }

    /// Where the content each file had when it was last synced is recorded.
    pub fn state_path(&self) -> String {
        paths::join(&self.state_home(), "dotsync/synced.json")
    }

    /// Where what the mirror's history held is remembered between reads.
    pub fn history_path(&self) -> String {
        paths::join(&self.state_home(), "dotsync/history.json")
    }

    fn state_home(&self) -> String {
        self.env
            .get("XDG_STATE_HOME")
            .map(|path| paths::expand_path(&path, &self.env))
            .unwrap_or_else(|| "/tmp".to_string())
    }

    fn validate(&self) -> Result<(), ConfigError> {
        for key in self.raw.keys() {
            if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
                return Err(ConfigError::key(format!(
                    "Unknown key '{key}'. Valid keys are: source, include, {}",
                    TOP_LEVEL_KEYS.join(", ")
                )));
            }
        }
        if let Some(Value::Table(sync)) = self.raw.get("sync") {
            for key in sync.keys() {
                if key != "mappings" && !SHORTHANDS.iter().any(|(name, _, _)| name == key) {
                    return Err(ConfigError::key(format!(
                        "Configuration error: Unknown [sync] key '{key}'. Valid keys are: mappings, {}",
                        SHORTHANDS
                            .iter()
                            .map(|(name, _, _)| *name)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
            }
        }
        let section = tables(self.raw.get(self.section).and_then(|s| s.get("mappings")));
        if section.is_empty() && !self.has_sync_mappings() {
            return Err(ConfigError::key(format!(
                "No [{}] mappings or [sync] mappings found in config file",
                self.section
            )));
        }

        let allowed = self.direction.hook_key();
        for (at, entry) in section.iter().enumerate() {
            let context = format!("{} mapping #{}", self.section, at + 1);
            if !entry.contains_key("src") || !entry.contains_key("dest") {
                return Err(ConfigError::key(format!(
                    "Configuration error in {context}: Each mapping must have 'src' and 'dest' keys."
                )));
            }
            unknown_keys(entry, SECTION_MAPPING_KEYS, &context)?;
            if let Some(Value::Table(hooks)) = entry.get("hooks") {
                let invalid: Vec<&str> = hooks
                    .keys()
                    .map(String::as_str)
                    .filter(|key| *key != allowed)
                    .collect();
                if !invalid.is_empty() {
                    return Err(ConfigError::key(format!(
                        "Configuration error in {context}: Only '{allowed}' hooks are allowed in [{}] mappings. Invalid key(s): {}",
                        self.section,
                        invalid.join(", ")
                    )));
                }
            }
        }

        let sync = match self.raw.get("sync") {
            None => return Ok(()),
            Some(Value::Table(sync)) => sync,
            Some(_) => {
                return Err(ConfigError::key(
                    "Configuration error: [sync] must be a table, not an array. Use [[sync.mappings]] for explicit mappings.",
                ));
            }
        };
        for (at, entry) in tables(sync.get("mappings")).iter().enumerate() {
            let context = format!("sync.mappings #{}", at + 1);
            if !entry.contains_key("local") || !entry.contains_key("remote") {
                return Err(ConfigError::key(format!(
                    "Configuration error in {context}: Each mapping must have 'local' and 'remote' keys."
                )));
            }
            unknown_keys(entry, SYNC_MAPPING_KEYS, &context)?;
            hook_keys(entry, &context)?;
        }
        for (name, _, _) in SHORTHANDS {
            for (at, entry) in tables(sync.get(*name)).iter().enumerate() {
                let context = format!("sync.{name} #{}", at + 1);
                unknown_keys(entry, SHORTHAND_KEYS, &context)?;
                hook_keys(entry, &context)?;
                if entry.contains_key("as") && !entry.contains_key("path") {
                    return Err(ConfigError::key(format!(
                        "Configuration error in {context}: 'as' renames 'path' in the mirror, so it needs a 'path'."
                    )));
                }
            }
        }
        Ok(())
    }

    fn has_sync_mappings(&self) -> bool {
        let Some(Value::Table(sync)) = self.raw.get("sync") else {
            return false;
        };
        !tables(sync.get("mappings")).is_empty()
            || SHORTHANDS
                .iter()
                .any(|(name, _, _)| !tables(sync.get(*name)).is_empty())
    }
}

fn read_vars(raw: &Table) -> Result<BTreeMap<String, String>, ConfigError> {
    let mut vars = BTreeMap::new();
    match raw.get("vars") {
        None => {}
        Some(Value::Table(table)) => {
            for (name, value) in table {
                let Value::String(value) = value else {
                    return Err(ConfigError::key(format!(
                        "Configuration error in [vars]: '{name}' must be a string path."
                    )));
                };
                vars.insert(name.clone(), value.clone());
            }
        }
        Some(_) => {
            return Err(ConfigError::key(
                "Configuration error: [vars] must be a table of NAME = \"path\".",
            ));
        }
    }
    Ok(vars)
}

fn read_glyphs(raw: &Table) -> Result<Option<GlyphForm>, ConfigError> {
    let Some(value) = raw.get("ui").and_then(|ui| ui.get("glyphs")) else {
        return Ok(None);
    };
    let word = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string);
    word.parse()
        .map(Some)
        .map_err(|error| ConfigError::key(format!("Configuration error in [ui] glyphs: {error}")))
}

fn unknown_keys(entry: &Table, known: &[&str], context: &str) -> Result<(), ConfigError> {
    let unknown: Vec<&str> = entry
        .keys()
        .map(String::as_str)
        .filter(|key| !known.contains(key))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(ConfigError::key(format!(
        "Configuration error in {context}: Unknown key(s): {}. Valid keys are: {}",
        unknown.join(", "),
        known.join(", ")
    )))
}

fn hook_keys(entry: &Table, context: &str) -> Result<(), ConfigError> {
    let Some(Value::Table(hooks)) = entry.get("hooks") else {
        return Ok(());
    };
    let invalid: Vec<&str> = hooks
        .keys()
        .map(String::as_str)
        .filter(|key| !HOOK_KEYS.contains(key))
        .collect();
    if invalid.is_empty() {
        return Ok(());
    }
    Err(ConfigError::key(format!(
        "Configuration error in {context}: Invalid hook key(s): {}. Valid keys are: {}",
        invalid.join(", "),
        HOOK_KEYS.join(", ")
    )))
}

/// A list of tables, or one table standing for a list of one.
fn tables(value: Option<&Value>) -> Vec<&Table> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_table).collect(),
        Some(Value::Table(table)) => vec![table],
        _ => Vec::new(),
    }
}

fn string(entry: &Table, key: &str) -> String {
    entry
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What every kind of mapping entry says the same way.
fn shared(entry: &Table, direction: Direction) -> Attributes {
    Attributes {
        force: boolean(entry, "force"),
        ignore: strings(entry.get("ignore")),
        only: strings(entry.get("only")),
        to_mirror: direction == Direction::Push,
        ..Attributes::default()
    }
}

fn boolean(entry: &Table, key: &str) -> bool {
    entry.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A string, or a list of strings.
fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(many)) => many
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ConfigErrorKind;
    use cli_ui::GlyphForm;
    use std::fs;

    struct Files {
        _dir: tempfile::TempDir,
        root: String,
    }

    impl Files {
        fn new() -> Files {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path())
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            Files { _dir: dir, root }
        }
        fn write(&self, name: &str, content: &str) -> String {
            let path = format!("{}/{name}", self.root);
            fs::create_dir_all(paths::dir_name(&path)).unwrap();
            fs::write(&path, content).unwrap();
            path
        }
        fn env(&self) -> Env {
            Env::fixed([
                ("HOME", format!("{}/home", self.root)),
                ("ROOT", self.root.clone()),
            ])
        }
        fn load(&self, content: &str, direction: Direction) -> Result<Config, ConfigError> {
            Config::load(&self.write("dotsync.toml", content), direction, &self.env())
        }
        fn message(&self, content: &str) -> String {
            self.load(content, Direction::Push).unwrap_err().message
        }
    }

    fn pairs(mappings: &[Mapping]) -> Vec<(String, String)> {
        mappings
            .iter()
            .map(|m| (m.original_src().to_string(), m.original_dest().to_string()))
            .collect()
    }

    #[test]
    fn a_missing_file_points_at_setup() {
        let files = Files::new();
        let error =
            Config::load("/nowhere/dotsync.toml", Direction::Push, &files.env()).unwrap_err();
        assert_eq!(error.kind, ConfigErrorKind::Missing);
        assert!(
            error
                .message
                .starts_with("Config file not found: /nowhere/dotsync.toml")
        );
        assert!(error.message.ends_with("  dotsync setup"));
    }

    #[test]
    fn a_two_way_mapping_is_oriented_by_the_direction() {
        let files = Files::new();
        let toml = "[[sync.mappings]]\nlocal = \"$ROOT/l\"\nremote = \"$ROOT/r\"\n";
        let push = files.load(toml, Direction::Push).unwrap();
        let pull = files.load(toml, Direction::Pull).unwrap();
        assert_eq!(
            pairs(&push.mappings()),
            [("$ROOT/l".into(), "$ROOT/r".into())]
        );
        assert_eq!(
            pairs(&pull.mappings()),
            [("$ROOT/r".into(), "$ROOT/l".into())]
        );
        assert_eq!(
            pairs(&pull.two_way()),
            [("$ROOT/l".into(), "$ROOT/r".into())]
        );
    }

    #[test]
    fn the_directions_own_mappings_come_before_the_two_way_ones_and_shorthands_last() {
        let files = Files::new();
        let config = files
            .load(
                "[[sync.xdg_config]]\npath = \"nvim\"\n\
                 [[sync.home]]\npath = \".zshenv\"\n\
                 [[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n\
                 [[push.mappings]]\nsrc = \"s\"\ndest = \"d\"\n",
                Direction::Push,
            )
            .unwrap();
        assert_eq!(
            pairs(&config.mappings()),
            [
                ("s".to_string(), "d".to_string()),
                ("a".to_string(), "b".to_string()),
                (
                    "$HOME/.zshenv".to_string(),
                    "$HOME_MIRROR/.zshenv".to_string()
                ),
                (
                    "$XDG_CONFIG_HOME/nvim".to_string(),
                    "$XDG_CONFIG_HOME_MIRROR/nvim".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_shorthand_with_no_path_is_its_whole_base() {
        let files = Files::new();
        let config = files
            .load("[[sync.xdg_config]]\nonly = [\"a\"]\n", Direction::Push)
            .unwrap();
        assert_eq!(
            pairs(&config.mappings()),
            [(
                "$XDG_CONFIG_HOME".to_string(),
                "$XDG_CONFIG_HOME_MIRROR".to_string()
            )]
        );
    }

    #[test]
    fn as_names_a_shorthands_path_differently_in_the_mirror() {
        let files = Files::new();
        let toml = "[[sync.xdg_config]]\npath = \"mise/machine.toml\"\nas = \"mise/work.toml\"\n";
        assert_eq!(
            pairs(&files.load(toml, Direction::Pull).unwrap().mappings()),
            [(
                "$XDG_CONFIG_HOME_MIRROR/mise/work.toml".to_string(),
                "$XDG_CONFIG_HOME/mise/machine.toml".to_string()
            )]
        );
        assert!(
            files
                .message("[[sync.xdg_config]]\nas = \"x\"\n")
                .contains("'as' renames 'path'")
        );
    }

    #[test]
    fn a_two_way_mapping_runs_post_sync_hooks_and_then_its_directions_own() {
        let files = Files::new();
        let toml = "[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n\
                    hooks = { post_sync = \"s\", post_push = [\"p\"], post_pull = [\"l\"] }\n";
        assert_eq!(
            files.load(toml, Direction::Push).unwrap().mappings()[0].hooks(),
            ["s", "p"]
        );
        assert_eq!(
            files.load(toml, Direction::Pull).unwrap().mappings()[0].hooks(),
            ["s", "l"]
        );
    }

    #[test]
    fn vars_define_what_the_environment_does_not() {
        let files = Files::new();
        let config = files
            .load(
                "[vars]\nMIRROR = \"~/dots\"\nROOT = \"/ignored\"\n\
                 [[sync.mappings]]\nlocal = \"$ROOT/l\"\nremote = \"$MIRROR/r\"\n",
                Direction::Push,
            )
            .unwrap();
        let mapping = &config.mappings()[0];
        assert_eq!(mapping.src(), format!("{}/l", files.root));
        assert_eq!(mapping.dest(), format!("{}/home/dots/r", files.root));
    }

    #[test]
    fn a_pointer_is_followed_and_the_source_is_the_file_a_person_edits() {
        let files = Files::new();
        let real = files.write(
            "repo/dotsync.toml",
            "[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n",
        );
        let config = files
            .load(&format!("source = \"{real}\"\n"), Direction::Push)
            .unwrap();
        assert_eq!(config.effective_path(), real);
        assert_eq!(config.provenance().files().len(), 2);
    }

    #[test]
    fn a_pointer_holds_nothing_else_and_never_points_at_another_pointer() {
        let files = Files::new();
        let chained = files.write("repo/chained.toml", "source = \"/x\"\n");
        assert!(
            files
                .message("source = \"/x\"\n[vars]\nA = \"b\"\n")
                .contains("'source' cannot be combined with other keys")
        );
        assert!(
            files
                .message(&format!("source = \"{chained}\"\n"))
                .contains("Chained sources are not supported")
        );
        assert!(
            files
                .message("source = \"$ROOT/none.toml\"\n")
                .contains("Source file not found")
        );
    }

    #[test]
    fn an_include_is_resolved_beside_the_file_that_names_it_and_its_mappings_come_first() {
        let files = Files::new();
        files.write(
            "repo/base.toml",
            "[[sync.mappings]]\nlocal = \"base-l\"\nremote = \"base-r\"\n[colors]\ndiff_additions = 1\n",
        );
        let real = files.write(
            "repo/machine.toml",
            "include = \"base.toml\"\n[[sync.mappings]]\nlocal = \"own-l\"\nremote = \"own-r\"\n[colors]\ndiff_additions = 2\n",
        );
        let config = files
            .load(&format!("source = \"{real}\"\n"), Direction::Push)
            .unwrap();
        assert_eq!(
            pairs(&config.mappings()),
            [
                ("base-l".to_string(), "base-r".to_string()),
                ("own-l".to_string(), "own-r".to_string())
            ]
        );
        assert_eq!(
            config.raw()["colors"]["diff_additions"].as_integer(),
            Some(2)
        );
        assert_eq!(
            config.provenance().includes,
            [format!("{}/repo/base.toml", files.root)]
        );
    }

    #[test]
    fn several_includes_merge_in_the_order_written() {
        let files = Files::new();
        files.write(
            "a.toml",
            "[[sync.mappings]]\nlocal = \"a\"\nremote = \"a\"\n",
        );
        files.write(
            "b.toml",
            "[[sync.mappings]]\nlocal = \"b\"\nremote = \"b\"\n",
        );
        let config = files
            .load("include = [\"a.toml\", \"b.toml\"]\n", Direction::Push)
            .unwrap();
        assert_eq!(
            pairs(&config.mappings()),
            [
                ("a".to_string(), "a".to_string()),
                ("b".to_string(), "b".to_string())
            ]
        );
    }

    #[test]
    fn an_include_never_includes_another_and_a_missing_one_is_named() {
        let files = Files::new();
        files.write("chained.toml", "include = \"x.toml\"\n");
        assert!(
            files
                .message("include = \"chained.toml\"\n")
                .contains("Chained includes are not supported")
        );
        assert!(
            files
                .message("include = \"none.toml\"\n")
                .contains(&format!(
                    "Included file not found: {}/none.toml",
                    files.root
                ))
        );
    }

    #[test]
    fn an_error_reached_through_a_pointer_names_every_file_up_to_the_one_that_broke() {
        let files = Files::new();
        files.write("repo/base.toml", "[[sync.mappings]]\nlocal = \"a\"\n");
        let real = files.write("repo/machine.toml", "include = \"base.toml\"\n");
        let host = files.write("dotsync.toml", &format!("source = \"{real}\"\n"));
        let error = Config::load(&host, Direction::Push, &files.env()).unwrap_err();
        assert!(
            error
                .message
                .contains("must have 'local' and 'remote' keys")
        );
        assert_eq!(
            error.chain,
            [host, real, format!("{}/repo/base.toml", files.root)]
        );
    }

    #[test]
    fn a_configuration_with_no_mappings_for_the_direction_is_refused() {
        let files = Files::new();
        assert_eq!(
            files.message("[[pull.mappings]]\nsrc = \"a\"\ndest = \"b\"\n"),
            "Config Error: No [push] mappings or [sync] mappings found in config file"
        );
    }

    #[test]
    fn a_mapping_missing_a_side_is_named_by_its_section_and_position() {
        let files = Files::new();
        assert_eq!(
            files.message("[[push.mappings]]\nsrc = \"a\"\n"),
            "Config Error: Configuration error in push mapping #1: Each mapping must have 'src' and 'dest' keys."
        );
        assert_eq!(
            files.message("[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n[[sync.mappings]]\nlocal = \"a\"\n"),
            "Config Error: Configuration error in sync.mappings #2: Each mapping must have 'local' and 'remote' keys."
        );
    }

    #[test]
    fn a_misspelled_key_is_an_error_naming_it_never_silently_ignored() {
        let files = Files::new();
        let message = files.message("[[sync.xdg_config]]\npath = \"zsh\"\ningore = [\"x\"]\n");
        assert!(
            message.contains("sync.xdg_config #1: Unknown key(s): ingore"),
            "{message}"
        );
        assert!(
            files
                .message("colours = 1\n[[sync.home]]\n")
                .contains("Unknown key 'colours'")
        );
        assert!(
            files
                .message("[[sync.xdg_confg]]\npath = \"x\"\n")
                .contains("Unknown [sync] key 'xdg_confg'")
        );
    }

    #[test]
    fn ui_glyphs_declares_one_of_the_three_forms_and_absent_declares_none() {
        let files = Files::new();
        let mapping = "[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n";
        assert_eq!(files.load(mapping, Direction::Push).unwrap().glyphs(), None);
        for form in GlyphForm::ALL {
            let toml = format!("[ui]\nglyphs = \"{form}\"\n{mapping}");
            assert_eq!(
                files.load(&toml, Direction::Push).unwrap().glyphs(),
                Some(form)
            );
        }
    }

    #[test]
    fn a_ui_glyphs_word_that_is_none_of_the_three_is_refused_naming_the_three() {
        let files = Files::new();
        let message = files.message(
            "[ui]\nglyphs = \"fancy\"\n[[sync.mappings]]\nlocal = \"a\"\nremote = \"b\"\n",
        );
        let refusal = "fancy".parse::<GlyphForm>().unwrap_err().to_string();
        assert_eq!(
            message,
            format!("Config Error: Configuration error in [ui] glyphs: {refusal}")
        );
        for form in GlyphForm::ALL {
            assert!(message.contains(form.word()), "{message}");
        }
    }

    #[test]
    fn a_one_way_mapping_takes_only_its_own_directions_hook() {
        let files = Files::new();
        assert_eq!(
            files.message(
                "[[push.mappings]]\nsrc = \"a\"\ndest = \"b\"\nhooks = { post_pull = \"x\" }\n"
            ),
            "Config Error: Configuration error in push mapping #1: Only 'post_push' hooks are allowed in [push] mappings. Invalid key(s): post_pull"
        );
        assert_eq!(
            files.message("[[sync.xdg_config]]\nhooks = { post_save = \"x\" }\n"),
            "Config Error: Configuration error in sync.xdg_config #1: Invalid hook key(s): post_save. Valid keys are: post_sync, post_push, post_pull"
        );
    }

    #[test]
    fn sync_written_as_a_list_is_refused_with_the_shape_to_use() {
        let files = Files::new();
        assert!(
            files
                .message("[[sync]]\nlocal = \"a\"\n[[push.mappings]]\nsrc = \"a\"\ndest = \"b\"\n")
                .contains("[sync] must be a table, not an array")
        );
    }

    #[test]
    fn watch_reads_its_own_section_with_the_two_way_mappings() {
        let files = Files::new();
        let path = files.write(
            "dotsync.toml",
            "[[watch.mappings]]\nsrc = \"w\"\ndest = \"d\"\n[[sync.mappings]]\nlocal = \"l\"\nremote = \"r\"\n",
        );
        let config = Config::load_watch(&path, &files.env()).unwrap();
        assert_eq!(
            pairs(&config.mappings()),
            [
                ("w".to_string(), "d".to_string()),
                ("l".to_string(), "r".to_string())
            ]
        );
    }

    #[test]
    fn a_mapping_that_moves_the_configuration_is_reported_by_which_side_it_is_on() {
        let files = Files::new();
        fs::create_dir_all(format!("{}/cfg", files.root)).unwrap();
        fs::create_dir_all(format!("{}/mirror", files.root)).unwrap();
        let host = files.write(
            "cfg/dotsync.toml",
            "[[sync.mappings]]\nlocal = \"$ROOT/cfg\"\nremote = \"$ROOT/mirror\"\n",
        );
        let push = Config::load(&host, Direction::Push, &files.env()).unwrap();
        let pull = Config::load(&host, Direction::Pull, &files.env()).unwrap();
        let role = |config: &Config| {
            self_references(&config.mappings(), config.provenance())
                .first()
                .map(|found| found.role)
        };
        assert_eq!(role(&push), Some(Role::CopiedOut));
        assert_eq!(role(&pull), Some(Role::Overwritten));
    }

    #[test]
    fn setup_writes_a_starter_that_loads_and_never_replaces_a_file() {
        let files = Files::new();
        let path = format!("{}/new/dotsync.toml", files.root);
        let written = write_default(&path, &files.env()).unwrap();
        assert_eq!(written, path);
        assert!(Config::load(&path, Direction::Push, &files.env()).is_ok());
        let again = write_default(&path, &files.env()).unwrap_err();
        assert!(again.message.contains("already exists"));
    }

    #[test]
    fn setup_with_a_source_writes_a_pointer_holding_the_absolute_path() {
        let files = Files::new();
        let real = files.write("repo/real.toml", "[[sync.home]]\npath = \"x\"\n");
        let path = format!("{}/pointer.toml", files.root);
        write_source_pointer(&path, "$ROOT/repo/real.toml", &files.env()).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains(&format!("source = \"{real}\""))
        );
        assert!(
            write_source_pointer(&format!("{path}2"), "$ROOT/none.toml", &files.env())
                .unwrap_err()
                .message
                .contains("Source file not found")
        );
    }
}
