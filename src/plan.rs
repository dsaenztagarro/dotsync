//! What a run would do, computed once before anything is shown or written:
//! every mapping's changes, and on a pull the orphans an `only` filter left
//! behind. A preview draws it, a run applies it whole, and a person can apply
//! any of its rows alone, in the run's direction or against it.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;

use crate::config::{Config, Direction};
use crate::engine::{self, Change, Diff, Kind};
use crate::error::TransferError;
use crate::fnmatch::{fnmatch, has_glob_meta};
use crate::fsutil::{self, Walk, exists, is_dir, is_file, is_symlink};
use crate::hook;
use crate::manifest::Manifest;
use crate::mapping::Mapping;
use crate::paths::{self, Env};
use crate::state::{SyncState, hash_file};
use crate::transfer;

/// How many timestamped backups a pull keeps.
pub const BACKUPS_KEPT: usize = 10;

/// The paths a run was narrowed to on the command line. Empty selects all.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    patterns: Vec<(String, String)>,
}

impl Filter {
    pub fn new(given: &[String], env: &Env) -> Filter {
        Filter {
            patterns: given
                .iter()
                .map(|raw| (raw.clone(), paths::sanitize_path(raw, env)))
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    /// A change is selected by a path that is it or holds it, on either
    /// side, by the tail of its path, or by a glob over its destination.
    pub fn selects(&self, change: &Change) -> bool {
        self.patterns.is_empty()
            || self.patterns.iter().any(|(raw, absolute)| {
                let tail = format!("/{}", raw.trim_start_matches("./").trim_end_matches('/'));
                paths::is_parent_or_same(absolute, &change.dest)
                    || paths::is_parent_or_same(absolute, &change.src)
                    || change.dest.ends_with(&tail)
                    || change.dest.contains(&format!("{tail}/"))
                    || (has_glob_meta(raw) && fnmatch(&format!("*{raw}"), &change.dest))
            })
    }
}

/// A destination file a pull placed earlier and its `only` no longer matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orphan {
    pub path: String,
    pub mapping: usize,
}

/// One change with the mapping that owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub change: Change,
    /// The owning mapping's position in the plan.
    pub mapping: usize,
    pub orphan: bool,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub direction: Direction,
    /// Every configured mapping, in the configuration's order.
    pub mappings: Vec<Mapping>,
    /// Each mapping's changes; `None` for one that is invalid and skipped.
    pub diffs: Vec<Option<Diff>>,
    pub orphans: Vec<Orphan>,
}

impl Plan {
    /// The mappings alone, with nothing compared: what `status` reads.
    pub fn undiffed(mappings: Vec<Mapping>, direction: Direction) -> Plan {
        let diffs = mappings.iter().map(|_| None).collect();
        Plan {
            direction,
            mappings,
            diffs,
            orphans: Vec::new(),
        }
    }

    pub fn compute(
        mappings: Vec<Mapping>,
        direction: Direction,
        manifests_root: &str,
        filter: &Filter,
    ) -> io::Result<Plan> {
        let mut diffs = Vec::with_capacity(mappings.len());
        for mapping in &mappings {
            if !mapping.valid() {
                diffs.push(None);
                continue;
            }
            let mut diff = engine::diff(mapping)?;
            diff.changes.retain(|change| filter.selects(change));
            diffs.push(Some(diff));
        }
        let mut plan = Plan {
            direction,
            mappings,
            diffs,
            orphans: Vec::new(),
        };
        if direction == Direction::Pull && filter.is_empty() {
            plan.orphans = plan.find_orphans(manifests_root);
        }
        Ok(plan)
    }

    fn find_orphans(&self, manifests_root: &str) -> Vec<Orphan> {
        let mut orphans = Vec::new();
        for (at, mapping) in self.mappings.iter().enumerate() {
            let Some(manifest) = orphan_manifest(mapping, manifests_root) else {
                continue;
            };
            if self.diffs[at].is_none() {
                continue;
            }
            for path in manifest.orphans(&dest_files_matching(mapping)) {
                if exists(&path) {
                    orphans.push(Orphan { path, mapping: at });
                }
            }
        }
        orphans.sort_by(|a, b| a.path.cmp(&b.path));
        orphans
    }

    pub fn has_differences(&self) -> bool {
        self.diffs.iter().flatten().any(Diff::any)
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.diffs
            .iter()
            .flatten()
            .map(|diff| diff.count(kind))
            .sum()
    }

    /// Changes, not counting orphans: the number a confirmation states.
    pub fn total(&self) -> usize {
        self.diffs
            .iter()
            .flatten()
            .map(|diff| diff.changes.len())
            .sum()
    }

    /// Every change, added then modified then removed, by path within each,
    /// with a pull's orphans last.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .diffs
            .iter()
            .enumerate()
            .filter_map(|(at, diff)| diff.as_ref().map(|diff| (at, diff)))
            .flat_map(|(at, diff)| {
                diff.changes.iter().map(move |change| Row {
                    change: change.clone(),
                    mapping: at,
                    orphan: false,
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            (a.change.kind, &a.change.display).cmp(&(b.change.kind, &b.change.display))
        });
        rows.extend(self.orphans.iter().map(|orphan| Row {
            change: Change {
                kind: Kind::Removed,
                rel: String::new(),
                display: orphan.path.clone(),
                src: String::new(),
                dest: orphan.path.clone(),
                directory: false,
            },
            mapping: orphan.mapping,
            orphan: true,
        }));
        rows
    }

    /// The hook commands a run of this plan would fire, files filled in.
    pub fn hook_preview(&self, force_hooks: bool) -> Vec<String> {
        let mut commands = Vec::new();
        for (at, mapping) in self.mappings.iter().enumerate() {
            let Some(diff) = &self.diffs[at] else {
                continue;
            };
            if let Some(changed) = changed_for_hooks(mapping, diff, force_hooks) {
                commands.extend(hook::preview(mapping, &changed));
            }
        }
        commands
    }
}

fn orphan_manifest(mapping: &Mapping, manifests_root: &str) -> Option<Manifest> {
    if !mapping.has_inclusions() || mapping.force() {
        return None;
    }
    let key = mapping.manifest_key()?;
    Some(Manifest::new(mapping.dest(), &key, manifests_root))
}

fn dest_files_matching(mapping: &Mapping) -> Vec<String> {
    let dest = mapping.dest();
    if !is_dir(dest) {
        return Vec::new();
    }
    fsutil::files_under(dest)
        .into_iter()
        .filter(|rel| mapping.include(&paths::join(dest, rel)))
        .collect()
}

/// The files a mapping's hooks act on: what was added and modified, or under
/// `--force-hooks` with nothing changed, every file at the destination.
/// `None` when the hooks do not run.
pub fn changed_for_hooks(mapping: &Mapping, diff: &Diff, force_hooks: bool) -> Option<Vec<String>> {
    if !mapping.has_hooks() {
        return None;
    }
    let mut changed = diff.displays(Kind::Added);
    changed.extend(diff.displays(Kind::Modified));
    if !changed.is_empty() {
        return Some(changed);
    }
    if !force_hooks {
        return None;
    }
    let dest = mapping.dest();
    let all: Vec<String> = if is_dir(dest) {
        fsutil::files_under(dest)
            .into_iter()
            .map(|rel| paths::join(dest, &rel))
            .collect()
    } else if is_file(dest) {
        vec![dest.to_string()]
    } else {
        Vec::new()
    };
    (!all.is_empty()).then_some(all)
}

/// What applying did.
#[derive(Debug, Default)]
pub struct Report {
    pub written: Vec<String>,
    pub removed: Vec<String>,
    pub failures: Vec<(String, TransferError)>,
    /// The folder the overwritten files were copied to first.
    pub backup: Option<String>,
    /// Older backups deleted to keep the newest ones.
    pub purged: Vec<String>,
    pub hooks: Vec<hook::Outcome>,
}

impl Report {
    pub fn changed(&self) -> usize {
        self.written.len() + self.removed.len()
    }

    /// One line saying what happened, failures included.
    pub fn summary(&self, direction: Direction) -> String {
        let verb = match direction {
            Direction::Push => "pushed",
            Direction::Pull => "pulled",
        };
        let mut line = format!("{verb} {} file{}", self.changed(), plural(self.changed()));
        if !self.failures.is_empty() {
            line.push_str(&format!(", {} failed", self.failures.len()));
        }
        let failed_hooks = self.hooks.iter().filter(|hook| !hook.succeeded).count();
        if failed_hooks > 0 {
            line.push_str(&format!(
                ", {failed_hooks} hook{} failed",
                plural(failed_hooks)
            ));
        }
        line
    }
}

pub fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// `YYYYMMDDHHMMSS` in local time, the name a backup folder takes.
fn timestamp() -> String {
    jiff::Zoned::now().strftime("%Y%m%d%H%M%S").to_string()
}

/// The folder a backup taken now goes to: one no earlier run has used, as
/// nothing a backup already holds is written over.
pub fn new_backup_root(config: &Config) -> String {
    let first = paths::join(&config.backups_root(), &timestamp());
    let mut root = first.clone();
    let mut n = 1;
    while fs::symlink_metadata(&root).is_ok() {
        n += 1;
        root = format!("{first}-{n:03}");
    }
    root
}

/// Deletes every backup past the newest [`BACKUPS_KEPT`], returning them.
pub fn purge_old_backups(config: &Config) -> Vec<String> {
    let root = config.backups_root();
    let mut backups: Vec<String> = fs::read_dir(&root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| paths::join(&root, &entry.file_name().to_string_lossy()))
                .collect()
        })
        .unwrap_or_default();
    backups.sort_by(|a, b| b.cmp(a));
    let purged: Vec<String> = backups.into_iter().skip(BACKUPS_KEPT).collect();
    for backup in &purged {
        let _ = fs::remove_dir_all(backup);
    }
    purged
}

/// Records what each `only` mapping of a pull now holds, which is what a later
/// pull finds its orphans against: a file an earlier pull put there and this
/// one could not remove stays in it.
pub fn record_manifests(mappings: &[&Mapping], manifests_root: &str) {
    for mapping in mappings {
        if let Some(manifest) = orphan_manifest(mapping, manifests_root) {
            let mut files = dest_files_matching(mapping);
            for file in manifest.read() {
                let left = paths::join(mapping.dest(), &file);
                if !files.contains(&file) && (is_file(&left) || is_symlink(&left)) {
                    files.push(file);
                }
            }
            let _ = manifest.write(&files);
        }
    }
}

/// The machine-side and mirror-side path of a change applied in `direction`.
fn sides(direction: Direction, change: &Change) -> (&str, &str) {
    match direction {
        Direction::Push => (&change.src, &change.dest),
        Direction::Pull => (&change.dest, &change.src),
    }
}

/// Records the content both sides now hold as each written file's base.
pub fn record_synced(state: &mut SyncState, direction: Direction, change: &Change) {
    let (local, remote) = sides(direction, change);
    match change.kind {
        Kind::Removed => state.forget(local),
        _ if change.directory => {}
        _ => {
            if let Ok(hash) = hash_file(&change.dest) {
                state.record(local, remote, hash);
            }
        }
    }
}

/// Applies `rows`, one file at a time, in `direction`: a whole run's, or the
/// ones a person picked, whichever way they picked to send them. `mappings`
/// are the rows' owners, oriented for `direction`. A pull copies each file or
/// link into a backup before it replaces or removes it, and leaves alone one it
/// could not save.
pub fn apply_rows(
    config: &Config,
    direction: Direction,
    mappings: &[Mapping],
    rows: &[Row],
    state: &mut SyncState,
) -> Report {
    let mut report = Report::default();
    let backup = (direction == Direction::Pull).then(|| new_backup_root(config));
    let mut backed_up = false;
    // The entries this run has put in place, however a later row spells them,
    // so none of them is saved as what it found.
    let mut placed = HashSet::new();

    let mut touched: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    // Removals first: a file may take the place of a folder they empty.
    let (removed, mut written): (Vec<&Row>, Vec<&Row>) = rows
        .iter()
        .partition(|row| row.change.kind == Kind::Removed);
    // Writes go in configuration order, whatever order the rows are listed
    // in, so the later of two mappings writing one file wins.
    written.sort_by_key(|row| row.mapping);
    for row in removed.into_iter().chain(written) {
        let change = &row.change;
        let mapping = &mappings[row.mapping];
        // Saved just before it is written: an earlier row may have pointed a
        // link above it somewhere else.
        let found = identity(&change.dest);
        let saved = match &backup {
            Some(root) if found.is_none_or(|entry| !placed.contains(&entry)) => {
                back_up(&change.dest, root)
            }
            _ => Ok(false),
        };
        let result = saved.and_then(|saved| {
            backed_up |= saved;
            match change.kind {
                Kind::Removed if change.directory => {
                    let _ = fs::remove_dir(&change.dest);
                    Ok(())
                }
                Kind::Removed => {
                    transfer::remove_file_and_prune(&change.dest, mapping.dest(), mapping.src())
                }
                // A mapping of one file names the content, wherever its source keeps it.
                _ if is_symlink(&change.src) && !change.rel.is_empty() => {
                    transfer::copy_symlink(&change.src, &change.dest)
                }
                _ if change.directory => {
                    fs::create_dir_all(&change.dest).map_err(|error| TransferError::from_io(&error))
                }
                _ => transfer::copy_file(&change.src, &change.dest),
            }
        });
        match result {
            Err(error) => report.failures.push((change.display.clone(), error)),
            Ok(()) => {
                record_synced(state, direction, change);
                if change.kind == Kind::Removed {
                    report.removed.push(change.display.clone());
                } else {
                    let now = identity(&change.dest);
                    placed.extend(now.filter(|_| now != found));
                    report.written.push(change.display.clone());
                    touched
                        .entry(row.mapping)
                        .or_default()
                        .push(change.display.clone());
                }
            }
        }
    }

    for (at, files) in touched {
        if mappings[at].has_hooks() {
            report.hooks.extend(hook::execute(&mappings[at], &files));
        }
    }
    if backed_up {
        report.backup = backup;
        report.purged = purge_old_backups(config);
    }
    let _ = state.save();
    report
}

/// Which entry is at `path`, a link being itself and not what it leads to.
fn identity(path: &str) -> Option<(u64, u64)> {
    let entry = fs::symlink_metadata(path).ok()?;
    Some((entry.dev(), entry.ino()))
}

/// Copies what is at `dest` into the backup at `root`, a link as a link, and
/// says whether there was anything to copy. It goes to its real path, the
/// folders above it spelled without links, so no path in a backup runs through
/// a link the backup holds. What the backup already holds there stays.
fn back_up(dest: &str, root: &str) -> Result<bool, TransferError> {
    let link = is_symlink(dest);
    if !link && !is_file(dest) {
        return Ok(false);
    }
    let failed = |reason: String| {
        TransferError::Other(format!(
            "Left as it was, the backup of '{dest}' failed: {reason}"
        ))
    };
    let folder =
        fs::canonicalize(paths::dir_name(dest)).map_err(|error| failed(error.to_string()))?;
    let real = paths::join(&folder.to_string_lossy(), &paths::base_name(dest));
    let target = paths::join(root, &real);
    let mut above = paths::dir_name(&target);
    while above.len() > root.len() {
        if is_symlink(&above) {
            return Err(failed(format!("'{above}' is a link")));
        }
        above = paths::dir_name(&above);
    }
    if fs::symlink_metadata(&target).is_ok_and(|held| !held.is_dir()) {
        return Ok(true);
    }
    let copied = if link {
        transfer::copy_symlink(dest, &target)
    } else {
        transfer::copy_file(dest, &target)
    };
    copied
        .map(|()| true)
        .map_err(|error| failed(error.message().to_string()))
}

/// Records, for a mapping just applied whole, every file its two sides now
/// agree on, so a later difference can be told from which side it came.
pub fn observe_synced(state: &mut SyncState, direction: Direction, mapping: &Mapping) {
    let (src, dest) = (mapping.src(), mapping.dest());
    let mut record = |src_file: &str, dest_file: &str| {
        if !is_file(src_file) || !is_file(dest_file) {
            return;
        }
        if fsutil::files_differ(src_file, dest_file).unwrap_or(true) {
            return;
        }
        let (local, remote) = match direction {
            Direction::Push => (src_file, dest_file),
            Direction::Pull => (dest_file, src_file),
        };
        if let Ok(hash) = hash_file(src_file)
            && state.base(local).is_none_or(|base| base.hash != hash)
        {
            state.record(local, remote, hash);
        }
    };
    if is_file(src) {
        record(src, dest);
        return;
    }
    let _ = fsutil::walk(src, &mut |path, directory| {
        if !mapping.bidirectional_include(path) || mapping.ignore(path) {
            return Ok(if directory {
                Walk::SkipDir
            } else {
                Walk::Continue
            });
        }
        if !directory {
            let rel = path[src.len()..].trim_start_matches('/');
            record(path, &paths::join(dest, rel));
        }
        Ok(Walk::Continue)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Env;

    pub(crate) struct World {
        _dir: tempfile::TempDir,
        pub root: String,
    }

    impl World {
        pub fn new() -> World {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path())
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            for folder in ["local", "mirror", "home"] {
                fs::create_dir_all(format!("{root}/{folder}")).unwrap();
            }
            World { _dir: dir, root }
        }
        pub fn at(&self, rel: &str) -> String {
            format!("{}/{rel}", self.root)
        }
        pub fn write(&self, rel: &str, content: &str) {
            fs::create_dir_all(paths::dir_name(&self.at(rel))).unwrap();
            fs::write(self.at(rel), content).unwrap();
        }
        pub fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.at(rel)).unwrap()
        }
        pub fn env(&self) -> Env {
            Env::fixed([
                ("HOME", self.at("home")),
                ("ROOT", self.root.clone()),
                ("XDG_DATA_HOME", self.at("data")),
                ("XDG_STATE_HOME", self.at("state")),
            ])
        }
        pub fn config(&self, extra: &str, direction: Direction) -> Config {
            self.write(
                "dotsync.toml",
                &format!(
                    "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n{extra}"
                ),
            );
            Config::load(&self.at("dotsync.toml"), direction, &self.env()).unwrap()
        }
        pub fn plan(&self, config: &Config) -> Plan {
            Plan::compute(
                config.mappings(),
                config.direction(),
                &config.manifests_root(),
                &Filter::default(),
            )
            .unwrap()
        }
    }

    fn displays(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.change.display.as_str()).collect()
    }

    #[test]
    fn rows_are_grouped_by_kind_and_sorted_by_path_within_each() {
        let world = World::new();
        world.write("local/z-new", "x");
        world.write("local/a-new", "x");
        world.write("local/changed", "new");
        world.write("mirror/changed", "old");
        let config = world.config("", Direction::Push);
        let plan = world.plan(&config);
        assert_eq!(
            displays(&plan.rows()),
            [
                "$ROOT/mirror/a-new",
                "$ROOT/mirror/z-new",
                "$ROOT/mirror/changed"
            ]
        );
        assert_eq!(plan.total(), 3);
        assert_eq!(plan.count(Kind::Added), 2);
    }

    #[test]
    fn a_run_narrowed_to_a_path_plans_only_what_is_under_it() {
        let world = World::new();
        world.write("local/nvim/init.lua", "x");
        world.write("local/zsh/.zshrc", "x");
        let config = world.config("", Direction::Push);
        let narrowed = |given: &str| {
            let filter = Filter::new(&[given.to_string()], &world.env());
            let plan = Plan::compute(
                config.mappings(),
                Direction::Push,
                &config.manifests_root(),
                &filter,
            )
            .unwrap();
            plan.rows()
                .iter()
                .map(|row| row.change.rel.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(narrowed(&world.at("local/nvim")), ["nvim", "nvim/init.lua"]);
        assert_eq!(narrowed("nvim/init.lua"), ["nvim/init.lua"]);
        assert_eq!(narrowed("zsh"), ["zsh", "zsh/.zshrc"]);
        assert_eq!(narrowed("*.lua"), ["nvim/init.lua"]);
        assert!(narrowed("nothing").is_empty());
    }

    #[test]
    fn one_row_applied_writes_that_file_and_leaves_the_others_pending() {
        let world = World::new();
        world.write("local/a", "a");
        world.write("local/b", "b");
        let config = world.config("", Direction::Push);
        let plan = world.plan(&config);
        let rows = plan.rows();
        let mut state = SyncState::load(&config.state_path());

        let report = apply_rows(
            &config,
            Direction::Push,
            &plan.mappings,
            &rows[..1],
            &mut state,
        );

        assert_eq!(report.written, ["$ROOT/mirror/a"]);
        assert_eq!(world.read("mirror/a"), "a");
        assert!(!exists(&world.at("mirror/b")));
        assert_eq!(displays(&world.plan(&config).rows()), ["$ROOT/mirror/b"]);
    }

    #[test]
    fn a_row_applied_against_the_runs_direction_takes_the_destinations_version() {
        let world = World::new();
        world.write("local/f", "local edit");
        world.write("mirror/f", "mirror version");
        let config = world.config("", Direction::Push);
        let plan = world.plan(&config);
        let row = &plan.rows()[0];
        let reversed = Row {
            change: Change {
                src: row.change.dest.clone(),
                dest: row.change.src.clone(),
                display: "$ROOT/local/f".to_string(),
                ..row.change.clone()
            },
            ..row.clone()
        };
        let mappings: Vec<Mapping> = plan.mappings.iter().map(Mapping::reversed).collect();
        let mut state = SyncState::load(&config.state_path());

        let report = apply_rows(&config, Direction::Pull, &mappings, &[reversed], &mut state);

        assert_eq!(world.read("local/f"), "mirror version");
        assert!(!world.plan(&config).has_differences());
        let backup = report.backup.expect("a pull backs up what it overwrites");
        assert_eq!(
            fs::read_to_string(format!("{backup}{}", world.at("local/f"))).unwrap(),
            "local edit"
        );
    }

    #[test]
    fn a_removed_row_deletes_the_file_and_the_folder_it_leaves_empty() {
        let world = World::new();
        world.write("mirror/old/stale", "x");
        let config = world.config("force = true\n", Direction::Push);
        let plan = world.plan(&config);
        let rows: Vec<Row> = plan
            .rows()
            .into_iter()
            .filter(|row| !row.change.directory)
            .collect();
        let mut state = SyncState::load(&config.state_path());

        let report = apply_rows(&config, Direction::Push, &plan.mappings, &rows, &mut state);

        assert_eq!(report.removed, ["$ROOT/mirror/old/stale"]);
        assert!(!exists(&world.at("mirror/old")));
    }

    #[test]
    fn applying_a_row_records_its_content_as_the_base_and_runs_its_mappings_hooks() {
        let world = World::new();
        world.write("local/f", "content");
        let marker = world.at("hook-ran");
        let config = world.config(
            &format!("hooks = {{ post_push = \"echo {{files}} > {marker}\" }}\n"),
            Direction::Push,
        );
        let plan = world.plan(&config);
        let mut state = SyncState::load(&config.state_path());

        let report = apply_rows(
            &config,
            Direction::Push,
            &plan.mappings,
            &plan.rows(),
            &mut state,
        );

        assert!(report.hooks[0].succeeded);
        assert_eq!(world.read("hook-ran").trim(), world.at("mirror/f"));
        let base = SyncState::load(&config.state_path());
        assert_eq!(
            base.base(&world.at("local/f"))
                .map(|synced| synced.hash.clone()),
            hash_file(&world.at("mirror/f")).ok()
        );
    }

    #[test]
    fn a_failure_is_reported_for_its_row_and_the_rest_still_apply() {
        let world = World::new();
        world.write("local/a", "a");
        world.write("local/b", "b");
        fs::create_dir_all(world.at("mirror/a")).unwrap();
        let config = world.config("", Direction::Push);
        let plan = world.plan(&config);
        let rows = vec![
            Row {
                change: Change {
                    kind: Kind::Modified,
                    rel: "a".into(),
                    display: "$ROOT/mirror/a".into(),
                    src: world.at("local/a"),
                    dest: world.at("mirror/a"),
                    directory: false,
                },
                mapping: 0,
                orphan: false,
            },
            plan.rows()[0].clone(),
        ];
        let mut state = SyncState::load(&config.state_path());

        let report = apply_rows(&config, Direction::Push, &plan.mappings, &rows, &mut state);

        assert_eq!(report.failures.len(), 1);
        assert!(matches!(
            report.failures[0].1,
            TransferError::TypeConflict(_)
        ));
        assert_eq!(world.read("mirror/b"), "b");
        assert_eq!(report.summary(Direction::Push), "pushed 1 file, 1 failed");
    }

    #[test]
    fn a_pull_finds_the_files_its_only_filter_stopped_matching() {
        let world = World::new();
        world.write("dotsync.toml", "[[sync.home]]\nonly = [\"keep\"]\n");
        world.write("homemirror/keep", "k");
        world.write("home/keep", "k");
        world.write("home/dropped", "d");
        let env = Env::fixed([
            ("HOME", world.at("home")),
            ("HOME_MIRROR", world.at("homemirror")),
            ("XDG_DATA_HOME", world.at("data")),
        ]);
        let config = Config::load(&world.at("dotsync.toml"), Direction::Pull, &env).unwrap();
        Manifest::new(&world.at("home"), "home", &config.manifests_root())
            .write(&["keep".to_string(), "dropped".to_string()])
            .unwrap();

        let plan = Plan::compute(
            config.mappings(),
            Direction::Pull,
            &config.manifests_root(),
            &Filter::default(),
        )
        .unwrap();

        assert_eq!(
            plan.orphans,
            [Orphan {
                path: world.at("home/dropped"),
                mapping: 0
            }]
        );
        let rows = plan.rows();
        assert!(rows[0].orphan);

        let mut state = SyncState::load(&config.state_path());
        apply_rows(&config, Direction::Pull, &plan.mappings, &rows, &mut state);
        assert!(!exists(&world.at("home/dropped")));
    }

    #[test]
    fn only_the_ten_newest_backups_are_kept() {
        let world = World::new();
        let config = world.config("", Direction::Pull);
        for n in 0..12 {
            fs::create_dir_all(format!("{}/202601010000{n:02}", config.backups_root())).unwrap();
        }
        let purged = purge_old_backups(&config);
        assert_eq!(purged.len(), 2);
        assert!(purged[0].ends_with("20260101000001"));
        assert!(!exists(&purged[1]));
    }

    #[test]
    fn a_whole_mapping_applied_records_every_file_its_sides_agree_on() {
        let world = World::new();
        world.write("local/same", "s");
        world.write("mirror/same", "s");
        world.write("local/differs", "l");
        world.write("mirror/differs", "m");
        let config = world.config("", Direction::Push);
        let mut state = SyncState::load(&config.state_path());

        observe_synced(&mut state, Direction::Push, &config.mappings()[0]);

        assert!(state.base(&world.at("local/same")).is_some());
        assert!(state.base(&world.at("local/differs")).is_none());
    }
}
