//! From the file dotsync was pointed at to one configuration tree: a `source`
//! pointer is followed, each `include` is merged underneath, and the files
//! read on the way are recorded, since the tree no longer names them.

use std::fs;

use toml::{Table, Value};

use crate::error::{ConfigError, ConfigErrorKind};
use crate::fsutil::exists;
use crate::paths::{self, Env};

/// The files on disk that produced a configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance {
    /// The file dotsync was pointed at.
    pub host: String,
    /// The file a `source` pointer names.
    pub source: Option<String>,
    /// The files `include` merged in, in the order written.
    pub includes: Vec<String>,
}

impl Provenance {
    /// The file a person edits to change this configuration.
    pub fn effective_path(&self) -> &str {
        self.source.as_deref().unwrap_or(&self.host)
    }

    pub fn files(&self) -> Vec<String> {
        let mut files = vec![self.host.clone()];
        files.extend(self.source.clone());
        files.extend(self.includes.iter().cloned());
        files
    }
}

pub fn resolve(path: &str, env: &Env) -> Result<(Table, Provenance), ConfigError> {
    let mut provenance = Provenance {
        host: path.to_string(),
        ..Provenance::default()
    };
    let raw = parse(path, &[])?;
    if !raw.contains_key("source") {
        return resolve_includes(raw, provenance, path, env);
    }

    let chain = vec![path.to_string()];
    let Some(Value::String(source)) = raw.get("source") else {
        return Err(ConfigError::key("'source' must be a string path").through(&chain));
    };
    if raw.len() > 1 {
        return Err(ConfigError::key(
            "'source' cannot be combined with other keys. The source file should contain the full configuration.",
        )
        .through(&chain));
    }
    let source_path = paths::expand_path(&paths::expand_env_vars(source, env), env);
    if !exists(&source_path) {
        return Err(
            ConfigError::path(format!("Source file not found: {source_path}")).through(&chain),
        );
    }
    provenance.source = Some(source_path.clone());
    let source_raw = parse(&source_path, &chain)?;
    if source_raw.contains_key("source") {
        return Err(ConfigError::key(format!(
            "Chained sources are not supported (found 'source' in {source_path})"
        ))
        .through(&[chain, vec![source_path]].concat()));
    }
    // An include resolves beside the file that names it, which is what lets a
    // configuration in a repository include its sibling base.
    resolve_includes(source_raw, provenance, &source_path, env)
}

fn parse(path: &str, chain: &[String]) -> Result<Table, ConfigError> {
    let through = [chain, &[path.to_string()]].concat();
    let text = fs::read_to_string(path).map_err(|error| {
        ConfigError::path(format!("failed to parse {path}: {error}")).through(&through)
    })?;
    text.parse::<Table>().map_err(|error| {
        ConfigError::key(format!(
            "failed to parse {path}: {}",
            error.to_string().trim_end()
        ))
        .through(&through)
    })
}

fn resolve_includes(
    mut config: Table,
    mut provenance: Provenance,
    including: &str,
    env: &Env,
) -> Result<(Table, Provenance), ConfigError> {
    let chain: Vec<String> = provenance
        .files()
        .into_iter()
        .take_while(|file| file != including)
        .chain([including.to_string()])
        .collect();
    let Some(include) = config.remove("include") else {
        return Ok((config, provenance));
    };
    let names: Vec<String> = match include {
        Value::String(name) => vec![name],
        Value::Array(names) if names.iter().all(Value::is_str) => names
            .iter()
            .map(|name| name.as_str().unwrap_or_default().to_string())
            .collect(),
        _ => {
            return Err(
                ConfigError::key("'include' must be a string path or a list of them")
                    .through(&chain),
            );
        }
    };

    let base_dir = paths::dir_name(including);
    let mut merged = Table::new();
    for name in names {
        let expanded = paths::expand_env_vars(&name, env);
        let include_path = if expanded.starts_with('~') || expanded.starts_with('/') {
            paths::expand_path(&expanded, env)
        } else {
            paths::join(&base_dir, &expanded)
        };
        if !exists(&include_path) {
            return Err(
                ConfigError::path(format!("Included file not found: {include_path}"))
                    .through(&chain),
            );
        }
        let base = parse(&include_path, &chain)?;
        if base.contains_key("include") {
            return Err(ConfigError::key(format!(
                "Chained includes are not supported (found 'include' in {include_path})"
            ))
            .through(&[chain, vec![include_path]].concat()));
        }
        provenance.includes.push(include_path);
        merged = deep_merge(merged, base);
    }
    Ok((deep_merge(merged, config), provenance))
}

/// Tables merge key by key, lists concatenate with the base first, and any
/// other value is replaced by the overlay's.
pub fn deep_merge(mut base: Table, overlay: Table) -> Table {
    for (key, over) in overlay {
        let merged = match (base.remove(&key), over) {
            (Some(Value::Table(under)), Value::Table(over)) => {
                Value::Table(deep_merge(under, over))
            }
            (Some(Value::Array(mut under)), Value::Array(over)) => {
                under.extend(over);
                Value::Array(under)
            }
            (_, over) => over,
        };
        base.insert(key, merged);
    }
    base
}

pub fn missing(path: &str) -> ConfigError {
    ConfigError::new(
        ConfigErrorKind::Missing,
        format!(
            "Config file not found: {path}\n\nTo create a default configuration file, run:\n  dotsync setup"
        ),
    )
}
