//! Where a machine and its mirror disagree, and which way each disagreement
//! leans. A run answers "what would a push do"; this answers the question
//! asked after switching machines: "which side is ahead, file by file".
//!
//! A file both sides hold with different content is classified against the
//! content they last agreed on. With no record of that, the mirror's git
//! history stands in: a machine copy that equals an earlier commit of the
//! mirror's file is behind it.

use std::io;

use crate::config::{Config, Direction};
use crate::engine::{self, Change, Kind};
use crate::fsutil::modified;
use crate::history::History;
use crate::mapping::{Invalidity, Mapping};
use crate::paths;
use crate::plan::Row;
use crate::repo::{self, RepoStatus, Roots};
use crate::state::{SyncState, hash_file};

/// Which way a difference should travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lean {
    /// Both sides changed since they last agreed: a person decides.
    Conflict,
    /// The machine is ahead: push it.
    Push,
    /// The mirror is ahead: pull it.
    Pull,
    /// They differ and nothing says which side moved.
    Unknown,
}

impl Lean {
    pub fn word(self) -> &'static str {
        match self {
            Lean::Conflict => "conflict",
            Lean::Push => "push",
            Lean::Pull => "pull",
            Lean::Unknown => "differs",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Both,
    LocalOnly,
    RemoteOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftRow {
    pub lean: Lean,
    /// Why it leans that way, in words a row can carry.
    pub reason: &'static str,
    pub presence: Presence,
    /// The machine-side path as the configuration writes it.
    pub display: String,
    /// The mirror-side path as the configuration writes it.
    pub remote_display: String,
    pub local: String,
    pub remote: String,
    pub rel: String,
    /// The owning two-way mapping's position in [`Drift::mappings`].
    pub mapping: usize,
}

impl DriftRow {
    /// What tells this row from every other in a read: its mapping and its
    /// path inside it. A machine path alone does not, since two mappings can
    /// share a machine folder.
    pub fn id(&self) -> (usize, &str) {
        (self.mapping, &self.rel)
    }

    /// Whether this row can be sent in `direction`: a file one side lacks
    /// can only travel from the side that has it.
    pub fn can(&self, direction: Direction) -> bool {
        !matches!(
            (self.presence, direction),
            (Presence::LocalOnly, Direction::Pull) | (Presence::RemoteOnly, Direction::Push)
        )
    }

    /// The row as a change to apply in `direction`.
    pub fn as_change(&self, direction: Direction) -> Row {
        let (src, dest, display) = match direction {
            Direction::Push => (&self.local, &self.remote, &self.remote_display),
            Direction::Pull => (&self.remote, &self.local, &self.display),
        };
        Row {
            change: Change {
                kind: match self.presence {
                    Presence::Both => Kind::Modified,
                    _ => Kind::Added,
                },
                rel: self.rel.clone(),
                display: display.clone(),
                src: src.clone(),
                dest: dest.clone(),
                directory: false,
            },
            mapping: self.mapping,
            orphan: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Drift {
    pub rows: Vec<DriftRow>,
    /// The two-way mappings, machine side as source.
    pub mappings: Vec<Mapping>,
    /// Each git repository a mirror path lives in.
    pub repos: Vec<RepoStatus>,
    /// The rows only the mirror's history can classify, by [`DriftRow::id`],
    /// under the repository that holds them; [`settle`] answers them.
    pub unsettled: Vec<(String, Vec<(usize, String)>)>,
}

impl Drift {
    pub fn count(&self, lean: Lean) -> usize {
        self.rows.iter().filter(|row| row.lean == lean).count()
    }

    pub fn aligned(&self) -> bool {
        self.rows.is_empty()
    }

    /// `3 to push · 1 to pull · 1 conflict`, or that the two sides agree.
    pub fn summary(&self) -> String {
        if self.rows.is_empty() {
            return "machine and mirror agree".to_string();
        }
        let mut parts = Vec::new();
        for (lean, label) in [
            (Lean::Push, "to push"),
            (Lean::Pull, "to pull"),
            (Lean::Conflict, "in conflict"),
            (Lean::Unknown, "unclassified"),
        ] {
            let count = self.count(lean);
            if count > 0 {
                parts.push(format!("{count} {label}"));
            }
        }
        parts.join(" · ")
    }

    /// Why a mapping could not be compared, when its mirror is not there: that
    /// is never two sides that agree.
    pub fn unread(&self) -> Option<String> {
        let missing = Invalidity::MirrorMissing;
        let (reason, fix) = missing.words();
        self.mappings
            .iter()
            .find(|one| one.invalidity().as_ref() == Some(&missing))
            .map(|one| format!("{}: {reason} — {fix}", one.original_dest()))
    }

    /// What a person should know before trusting the read.
    pub fn caveats(&self) -> Vec<String> {
        let mut caveats = repo_caveats(&self.repos);
        caveats.extend(self.unread());
        caveats
    }
}

/// Each git repository a two-way mapping's mirror side lives in.
pub fn mirror_repos(config: &Config, fetch: bool) -> Vec<RepoStatus> {
    repos_of(config, fetch, &mut Roots::default())
}

fn repos_of(config: &Config, fetch: bool, found: &mut Roots) -> Vec<RepoStatus> {
    let mut roots: Vec<String> = Vec::new();
    for mapping in config.sync_mappings(Direction::Push) {
        if let Some(root) = found.of(mapping.dest())
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    roots
        .iter()
        .filter_map(|root| {
            let unreachable = fetch && !repo::fetch(root);
            Some(RepoStatus {
                unreachable,
                ..repo::status(root)?
            })
        })
        .collect()
}

/// What a mirror repository's state means for the next sync, one line for
/// each thing a person should do first.
pub fn repo_caveats(repos: &[RepoStatus]) -> Vec<String> {
    let mut caveats = Vec::new();
    for repo in repos {
        let name = if repos.len() == 1 {
            "the mirror".to_string()
        } else {
            paths::base_name(&repo.root).to_string()
        };
        if repo.unreachable {
            caveats.push(format!(
                "{name}'s remote could not be reached — what it holds there is as of the last fetch"
            ));
        }
        if repo.behind > 0 {
            caveats.push(format!(
                "{name} is {} commit{} behind {} — pull the repository first",
                repo.behind,
                crate::plan::plural(repo.behind),
                repo.upstream.as_deref().unwrap_or("its upstream"),
            ));
        }
        if repo.dirty > 0 {
            caveats.push(format!(
                "{name} holds {} uncommitted file{}",
                repo.dirty,
                crate::plan::plural(repo.dirty),
            ));
        } else if repo.ahead > 0 {
            caveats.push(format!(
                "{name} is {} commit{} ahead of {} — push the repository to share it",
                repo.ahead,
                crate::plan::plural(repo.ahead),
                repo.upstream.as_deref().unwrap_or("its upstream"),
            ));
        }
    }
    caveats
}

/// Reads every two-way mapping in both directions and classifies every row.
/// `fetch` asks each mirror repository's remote first, so "behind" is true as
/// of now.
pub fn drift(config: &Config, state: &SyncState, fetch: bool) -> io::Result<Drift> {
    let mut found = read(config, state, fetch)?;
    settle(&mut found, &mut History::of(config));
    Ok(found)
}

/// Reads every two-way mapping in both directions, classifying every row but
/// those only the mirror's history can, which it lists in
/// [`Drift::unsettled`] and leaves leaning nowhere.
pub fn read(config: &Config, state: &SyncState, fetch: bool) -> io::Result<Drift> {
    let mappings = config.sync_mappings(Direction::Push);
    let mut rows = Vec::new();
    let mut found = Roots::default();
    let mut unsettled: Vec<(String, Vec<(usize, String)>)> = Vec::new();

    for (at, mapping) in mappings.iter().enumerate() {
        let root = found.of(mapping.dest());
        let local_display = |rel: &str| paths::join(mapping.original_src(), rel);
        // One side may be missing whole, so each direction answers for itself.
        for change in engine::diff(mapping)?.changes {
            if change.directory || change.kind == Kind::Removed || in_git_dir(&change.rel) {
                continue;
            }
            let (lean, reason, presence) = match change.kind {
                Kind::Modified => {
                    let (lean, reason) = match (classify(state, &change.src, &change.dest), &root) {
                        (Some(classified), _) => classified,
                        (None, Some(root)) => {
                            let id = (at, change.rel.clone());
                            match unsettled.iter_mut().find(|(known, _)| known == root) {
                                Some((_, waiting)) => waiting.push(id),
                                None => unsettled.push((root.clone(), vec![id])),
                            }
                            AWAITING_HISTORY
                        }
                        (None, None) => unclassified(&change.src, &change.dest),
                    };
                    (lean, reason, Presence::Both)
                }
                _ if state.base(&change.src).is_some() => (
                    Lean::Unknown,
                    "synced before, now gone from the mirror",
                    Presence::LocalOnly,
                ),
                _ => (Lean::Push, "only on this machine", Presence::LocalOnly),
            };
            rows.push(DriftRow {
                lean,
                reason,
                presence,
                display: local_display(&change.rel),
                remote_display: change.display,
                local: change.src,
                remote: change.dest,
                rel: change.rel,
                mapping: at,
            });
        }
        for change in engine::diff(&mapping.reversed())?.changes {
            if change.directory || change.kind != Kind::Added || in_git_dir(&change.rel) {
                continue;
            }
            let (lean, reason) = if state.base(&change.dest).is_some() {
                (Lean::Unknown, "synced before, now gone from this machine")
            } else {
                (Lean::Pull, "only in the mirror")
            };
            rows.push(DriftRow {
                lean,
                reason,
                presence: Presence::RemoteOnly,
                display: change.display,
                remote_display: paths::join(mapping.original_dest(), &change.rel),
                local: change.dest,
                remote: change.src,
                rel: change.rel,
                mapping: at,
            });
        }
    }
    sort(&mut rows);

    let repos = repos_of(config, fetch, &mut found);
    Ok(Drift {
        rows,
        mappings,
        repos,
        unsettled,
    })
}

/// Classifies the rows a [`read`] left to the mirror's history, one walk of
/// it per repository at most.
pub fn settle(drift: &mut Drift, history: &mut History) {
    for (root, waiting) in std::mem::take(&mut drift.unsettled) {
        let at: Vec<usize> = waiting
            .iter()
            .filter_map(|(mapping, rel)| {
                drift
                    .rows
                    .iter()
                    .position(|row| row.id() == (*mapping, rel.as_str()))
            })
            .collect();
        let pairs: Vec<(&str, &str)> = at
            .iter()
            .map(|&at| {
                (
                    drift.rows[at].remote.as_str(),
                    drift.rows[at].local.as_str(),
                )
            })
            .collect();
        let held = history.held_before(&root, &pairs);
        for (at, held) in at.into_iter().zip(held) {
            let row = &mut drift.rows[at];
            (row.lean, row.reason) = if held {
                (Lean::Pull, "this machine holds an earlier commit of it")
            } else {
                unclassified(&row.local, &row.remote)
            };
        }
    }
    sort(&mut drift.rows);
}

fn sort(rows: &mut [DriftRow]) {
    rows.sort_by(|a, b| (a.lean, &a.display).cmp(&(b.lean, &b.display)));
}

/// A mirror rooted at its repository holds git's own files, which are the
/// repository's, never a dotfile's.
fn in_git_dir(rel: &str) -> bool {
    rel == ".git" || rel.starts_with(".git/")
}

/// A row waiting for the mirror's history to say which way it leans.
const AWAITING_HISTORY: (Lean, &str) = (
    Lean::Unknown,
    "never synced here; reading the mirror's history",
);

/// The lean against the content last synced, `None` with no record of it.
fn classify(state: &SyncState, local: &str, remote: &str) -> Option<(Lean, &'static str)> {
    let base = state.base(local)?;
    let unchanged = |path: &str| hash_file(path).is_ok_and(|hash| hash == base.hash);
    Some(if unchanged(local) {
        (Lean::Pull, "changed in the mirror since the last sync")
    } else if unchanged(remote) {
        (Lean::Push, "changed on this machine since the last sync")
    } else {
        (Lean::Conflict, "changed on both sides since the last sync")
    })
}

/// A difference nothing classifies, said with which side was written last.
fn unclassified(local: &str, remote: &str) -> (Lean, &'static str) {
    match (modified(local), modified(remote)) {
        (Some(l), Some(r)) if l > r => {
            (Lean::Unknown, "never synced here; this machine's is newer")
        }
        (Some(l), Some(r)) if r > l => (Lean::Unknown, "never synced here; the mirror's is newer"),
        _ => (Lean::Unknown, "never synced here"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Env;
    use std::fs;

    struct World {
        _dir: tempfile::TempDir,
        root: String,
    }

    impl World {
        fn new() -> World {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path())
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            fs::create_dir_all(format!("{root}/local")).unwrap();
            fs::create_dir_all(format!("{root}/mirror")).unwrap();
            World { _dir: dir, root }
        }
        fn at(&self, rel: &str) -> String {
            format!("{}/{rel}", self.root)
        }
        fn write(&self, rel: &str, content: &str) {
            fs::create_dir_all(paths::dir_name(&self.at(rel))).unwrap();
            fs::write(self.at(rel), content).unwrap();
        }
        fn config(&self) -> Config {
            self.write(
                "dotsync.toml",
                "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror\"\n",
            );
            let env = Env::fixed([
                ("HOME", self.at("home")),
                ("ROOT", self.root.clone()),
                ("XDG_STATE_HOME", self.at("state")),
            ]);
            Config::load(&self.at("dotsync.toml"), Direction::Push, &env).unwrap()
        }
        /// Both sides holding `content`, recorded as synced.
        fn synced(&self, state: &mut SyncState, name: &str, content: &str) {
            self.write(&format!("local/{name}"), content);
            self.write(&format!("mirror/{name}"), content);
            state.record(
                &self.at(&format!("local/{name}")),
                &self.at(&format!("mirror/{name}")),
                hash_file(&self.at(&format!("local/{name}"))).unwrap(),
            );
        }
        fn leans(&self, state: &SyncState) -> Vec<(String, Lean)> {
            drift(&self.config(), state, false)
                .unwrap()
                .rows
                .into_iter()
                .map(|row| (row.rel, row.lean))
                .collect()
        }
    }

    #[test]
    fn two_sides_that_agree_have_no_drift() {
        let world = World::new();
        world.write("local/f", "same");
        world.write("mirror/f", "same");
        let found = drift(&world.config(), &SyncState::default(), false).unwrap();
        assert!(found.aligned());
        assert_eq!(found.summary(), "machine and mirror agree");
    }

    #[test]
    fn a_file_only_one_side_holds_leans_toward_the_side_that_lacks_it() {
        let world = World::new();
        world.write("local/mine", "x");
        world.write("mirror/theirs", "x");
        assert_eq!(
            world.leans(&SyncState::default()),
            [
                ("mine".to_string(), Lean::Push),
                ("theirs".to_string(), Lean::Pull)
            ]
        );
    }

    #[test]
    fn a_difference_is_classified_against_the_content_last_synced() {
        let world = World::new();
        let mut state = SyncState::default();
        for name in ["edited-here", "edited-there", "edited-both"] {
            world.synced(&mut state, name, "base");
        }
        world.write("local/edited-here", "mine");
        world.write("mirror/edited-there", "theirs");
        world.write("local/edited-both", "mine");
        world.write("mirror/edited-both", "theirs");

        assert_eq!(
            world.leans(&state),
            [
                ("edited-both".to_string(), Lean::Conflict),
                ("edited-here".to_string(), Lean::Push),
                ("edited-there".to_string(), Lean::Pull),
            ]
        );
    }

    #[test]
    fn a_difference_with_no_record_of_a_sync_is_not_guessed() {
        let world = World::new();
        world.write("local/f", "one");
        world.write("mirror/f", "two");
        let found = drift(&world.config(), &SyncState::default(), false).unwrap();
        assert_eq!(found.rows[0].lean, Lean::Unknown);
        assert!(found.rows[0].reason.starts_with("never synced here"));
        assert_eq!(found.summary(), "1 unclassified");
    }

    #[test]
    fn a_synced_file_one_side_then_lost_is_not_read_as_new_on_the_other() {
        let world = World::new();
        let mut state = SyncState::default();
        world.synced(&mut state, "f", "base");
        fs::remove_file(world.at("mirror/f")).unwrap();
        let found = drift(&world.config(), &state, false).unwrap();
        assert_eq!(found.rows[0].lean, Lean::Unknown);
        assert_eq!(
            found.rows[0].reason,
            "synced before, now gone from the mirror"
        );
        assert!(found.rows[0].can(Direction::Push));
        assert!(!found.rows[0].can(Direction::Pull));
    }

    #[test]
    fn a_machine_copy_equal_to_an_earlier_commit_of_the_mirror_is_behind_it() {
        let world = World::new();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(world.at("mirror"))
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        world.write("mirror/f", "v1\n");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "v1"]);
        world.write("mirror/f", "v2\n");
        git(&["commit", "-q", "-am", "v2"]);
        world.write("local/f", "v1\n");

        let found = drift(&world.config(), &SyncState::default(), false).unwrap();

        assert_eq!(found.rows[0].lean, Lean::Pull);
        assert_eq!(
            found.rows[0].reason,
            "this machine holds an earlier commit of it"
        );
        assert!(found.unsettled.is_empty());
        assert_eq!(found.repos.len(), 1);
        assert_eq!(found.repos[0].branch, "main");

        let mut read = read(&world.config(), &SyncState::default(), false).unwrap();
        assert_eq!(
            (read.rows[0].lean, read.rows[0].reason),
            (
                Lean::Unknown,
                "never synced here; reading the mirror's history"
            ),
            "a read lists the row before the history answers it"
        );
        assert_eq!(
            read.unsettled,
            [(world.at("mirror"), vec![(0, "f".to_string())])]
        );
        settle(&mut read, &mut History::default());
        assert_eq!(read.rows, found.rows);
        assert!(read.unsettled.is_empty());
    }

    #[test]
    fn two_mappings_of_one_machine_folder_each_classify_against_their_own_mirror() {
        let world = World::new();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(world.at("mirror"))
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        world.write("mirror/a/f", "v1\n");
        world.write("mirror/b/f", "other\n");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "v1"]);
        world.write("mirror/a/f", "v2\n");
        git(&["commit", "-q", "-am", "v2"]);
        world.write("local/f", "v1\n");
        world.write(
            "dotsync.toml",
            "[[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror/a\"\n\
             [[sync.mappings]]\nlocal = \"$ROOT/local\"\nremote = \"$ROOT/mirror/b\"\n",
        );
        let env = Env::fixed([
            ("HOME", world.at("home")),
            ("ROOT", world.root.clone()),
            ("XDG_STATE_HOME", world.at("state")),
        ]);
        let config = Config::load(&world.at("dotsync.toml"), Direction::Push, &env).unwrap();

        let found = drift(&config, &SyncState::default(), false).unwrap();

        let leans: Vec<(&str, Lean, &str)> = found
            .rows
            .iter()
            .map(|row| (row.remote_display.as_str(), row.lean, row.reason))
            .collect();
        assert_eq!(
            leans[0],
            (
                "$ROOT/mirror/a/f",
                Lean::Pull,
                "this machine holds an earlier commit of it"
            )
        );
        assert_eq!(leans[1].0, "$ROOT/mirror/b/f");
        assert!(
            leans[1].2.starts_with("never synced here"),
            "{:?}",
            leans[1]
        );
        assert_ne!(leans[1].2, AWAITING_HISTORY.1, "every row is settled");
    }

    #[test]
    fn two_mappings_in_two_repositories_each_classify_against_their_own_history() {
        let world = World::new();
        let git = |repo: &str, args: &[&str]| {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(world.at(repo))
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}");
        };
        for repo in ["mirror-a", "mirror-b"] {
            fs::create_dir_all(world.at(repo)).unwrap();
            git(repo, &["init", "-q", "-b", "main"]);
            world.write(&format!("{repo}/sub/f"), "v1\n");
            git(repo, &["add", "."]);
            git(repo, &["commit", "-q", "-m", "v1"]);
            world.write(&format!("{repo}/sub/f"), "v2\n");
            git(repo, &["commit", "-q", "-am", "v2"]);
        }
        world.write("local-a/f", "v1\n");
        world.write("local-b/f", "mine\n");
        world.write(
            "dotsync.toml",
            "[[sync.mappings]]\nlocal = \"$ROOT/local-a\"\nremote = \"$ROOT/mirror-a/sub\"\n\
             [[sync.mappings]]\nlocal = \"$ROOT/local-b\"\nremote = \"$ROOT/mirror-b/sub\"\n",
        );
        let env = Env::fixed([
            ("HOME", world.at("home")),
            ("ROOT", world.root.clone()),
            ("XDG_STATE_HOME", world.at("state")),
        ]);
        let config = Config::load(&world.at("dotsync.toml"), Direction::Push, &env).unwrap();

        let found = drift(&config, &SyncState::default(), false).unwrap();

        let leans: Vec<(&str, Lean)> = found
            .rows
            .iter()
            .map(|row| (row.display.as_str(), row.lean))
            .collect();
        assert_eq!(
            leans,
            [
                ("$ROOT/local-a/f", Lean::Pull),
                ("$ROOT/local-b/f", Lean::Unknown)
            ]
        );
        assert_eq!(found.repos.len(), 2);
    }

    #[test]
    fn a_row_becomes_a_change_in_the_direction_it_is_sent() {
        let world = World::new();
        world.write("local/f", "one");
        world.write("mirror/f", "two");
        let found = drift(&world.config(), &SyncState::default(), false).unwrap();
        let push = found.rows[0].as_change(Direction::Push);
        let pull = found.rows[0].as_change(Direction::Pull);
        assert_eq!(push.change.dest, world.at("mirror/f"));
        assert_eq!(push.change.display, "$ROOT/mirror/f");
        assert_eq!(pull.change.dest, world.at("local/f"));
        assert_eq!(pull.change.display, "$ROOT/local/f");
    }

    #[test]
    fn a_mirror_behind_its_upstream_says_to_pull_it_first() {
        let found = Drift {
            repos: vec![RepoStatus {
                root: "/code/dotfiles".to_string(),
                branch: "main".to_string(),
                upstream: Some("origin/main".to_string()),
                ahead: 0,
                behind: 3,
                dirty: 2,
                fetched: None,
                unreachable: false,
            }],
            ..Drift::default()
        };
        assert_eq!(
            found.caveats(),
            [
                "the mirror is 3 commits behind origin/main — pull the repository first",
                "the mirror holds 2 uncommitted files",
            ]
        );
    }
}
