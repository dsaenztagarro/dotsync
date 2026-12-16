//! The mirror as a git repository: which branch it is on, how far it is from
//! its upstream, and whether a file's content is one the mirror once held.
//! Switching machines goes wrong here first: a mirror that was never pulled
//! makes a `dotsync pull` install stale files, and a `dotsync push` bury what
//! the other machine pushed. Everything is read through the git CLI; a mirror
//! that is no repository, or a machine without git, reads as nothing.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use crate::paths;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    pub root: String,
    pub branch: String,
    /// The upstream branch, when the branch tracks one.
    pub upstream: Option<String>,
    /// Commits the branch has that its upstream lacks.
    pub ahead: usize,
    /// Commits the upstream has that the branch lacks, as of the last fetch.
    pub behind: usize,
    /// Files changed and not committed.
    pub dirty: usize,
    /// When the repository last fetched.
    pub fetched: Option<SystemTime>,
}

impl RepoStatus {
    pub fn aligned(&self) -> bool {
        self.ahead == 0 && self.behind == 0 && self.dirty == 0
    }
}

fn command(dir: &str, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE");
    command
}

fn git(dir: &str, args: &[&str]) -> Option<String> {
    let output = command(dir, args).output().ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string()
    })
}

fn git_fed(dir: &str, args: &[&str], input: &str) -> Option<String> {
    let mut child = command(dir, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let fed = child.stdin.take()?.write_all(input.as_bytes()).is_ok();
    let output = child.wait_with_output().ok()?;
    (fed && output.status.success()).then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The repository holding `path`, when there is one.
pub fn root_of(path: &str) -> Option<String> {
    Roots::default().of(path)
}

/// The repositories a read has found, so each is asked of git once however
/// many paths live in it.
#[derive(Debug, Default)]
pub struct Roots {
    by_holder: HashMap<String, Option<String>>,
}

impl Roots {
    pub fn of(&mut self, path: &str) -> Option<String> {
        let mut dir = path.to_string();
        while !crate::fsutil::is_dir(&dir) {
            let parent = paths::dir_name(&dir);
            if parent == dir {
                return None;
            }
            dir = parent;
        }
        let ask =
            |dir: &str| git(dir, &["rev-parse", "--show-toplevel"]).filter(|root| !root.is_empty());
        // Inside a git directory there is no work tree to name, and the
        // nearest `.git` above would answer for the wrong place.
        if dir.split('/').any(|part| part == ".git") {
            return ask(&dir);
        }
        let holder = nearest_holding_git(&dir)?;
        self.by_holder
            .entry(holder)
            .or_insert_with_key(|holder| ask(holder))
            .clone()
    }
}

/// The nearest of `dir` and its ancestors holding a `.git`, the directory
/// git's own discovery stops at.
fn nearest_holding_git(dir: &str) -> Option<String> {
    Path::new(dir)
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .and_then(|dir| dir.to_str())
        .map(str::to_string)
}

/// Asks the remote what it has, so `behind` is true as of now.
pub fn fetch(root: &str) -> bool {
    git(root, &["fetch", "--quiet"]).is_some()
}

pub fn status(root: &str) -> Option<RepoStatus> {
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let upstream = git(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .filter(|name| !name.is_empty());
    let (ahead, behind) = upstream
        .as_ref()
        .and_then(|_| {
            git(
                root,
                &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
            )
        })
        .and_then(|counts| {
            let mut parts = counts.split_whitespace().map(|n| n.parse::<usize>().ok());
            Some((parts.next()??, parts.next()??))
        })
        .unwrap_or((0, 0));
    let dirty = git(root, &["status", "--porcelain"])
        .map(|lines| lines.lines().filter(|line| !line.is_empty()).count())
        .unwrap_or(0);
    let git_dir = git(root, &["rev-parse", "--absolute-git-dir"])?;
    let fetched = fs::metadata(format!("{git_dir}/FETCH_HEAD"))
        .and_then(|meta| meta.modified())
        .ok();
    Some(RepoStatus {
        root: root.to_string(),
        branch,
        upstream,
        ahead,
        behind,
        dirty,
        fetched,
    })
}

/// For each `(tracked, file)`, whether the content of `file` is a version the
/// repository once committed at `tracked`. A machine copy that is one is
/// behind the mirror, never ahead of it.
///
/// One history walk answers every pair: a walk per file costs a third of a
/// second in a mirror of a few thousand commits.
pub fn held_before(root: &str, pairs: &[(&str, &str)]) -> Vec<bool> {
    let prefix = format!("{root}/");
    let asked: Vec<(usize, &str, &str)> = pairs
        .iter()
        .enumerate()
        .filter_map(|(at, (tracked, file))| {
            tracked
                .strip_prefix(&prefix)
                .map(|relative| (at, relative, *file))
        })
        .collect();
    let mut held = vec![false; pairs.len()];
    if asked.is_empty() {
        return held;
    }
    let blobs = hash_objects(
        root,
        &asked.iter().map(|(_, _, file)| *file).collect::<Vec<_>>(),
    );
    let history = blobs_held(
        root,
        &asked.iter().map(|(_, rel, _)| *rel).collect::<Vec<_>>(),
    );
    for ((at, relative, _), blob) in asked.iter().zip(blobs) {
        held[*at] = blob.is_some_and(|blob| {
            history
                .get(*relative)
                .is_some_and(|blobs| blobs.contains(&blob))
        });
    }
    held
}

/// The object id git would give each file's content, `None` for a file it
/// could not read.
fn hash_objects(root: &str, files: &[&str]) -> Vec<Option<String>> {
    let one_by_one = || {
        files
            .iter()
            .map(|file| git(root, &["hash-object", file]))
            .collect()
    };
    if files.iter().any(|file| file.contains('\n')) {
        return one_by_one();
    }
    let input: String = files.iter().map(|file| format!("{file}\n")).collect();
    match git_fed(root, &["hash-object", "--stdin-paths"], &input) {
        Some(out) if out.lines().count() == files.len() => {
            out.lines().map(|id| Some(id.to_string())).collect()
        }
        // One unreadable file fails the whole batch.
        _ => one_by_one(),
    }
}

/// Every object each path held in a commit reachable from `HEAD`.
fn blobs_held(root: &str, relatives: &[&str]) -> HashMap<String, HashSet<String>> {
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "-z",
        "--format=",
        "--",
    ];
    args.extend_from_slice(relatives);
    let mut held: HashMap<String, HashSet<String>> = HashMap::new();
    let Some(out) = git(root, &args) else {
        return held;
    };
    // `:<mode> <mode> <old> <new> <status>` then the path, each NUL-ended.
    let mut tokens = out.split('\0').map(|token| token.trim_start_matches('\n'));
    while let Some(token) = tokens.next() {
        let Some(meta) = token.strip_prefix(':') else {
            continue;
        };
        let Some(path) = tokens.next() else {
            break;
        };
        let ids = held.entry(path.to_string()).or_default();
        for id in meta.split_whitespace().skip(2).take(2) {
            if !id.bytes().all(|byte| byte == b'0') {
                ids.insert(id.to_string());
            }
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &str, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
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
        assert!(status.status.success(), "{args:?}: {status:?}");
    }

    fn repository() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path())
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        run(&root, &["init", "-q", "-b", "main"]);
        (dir, root)
    }

    #[test]
    fn a_path_outside_any_repository_has_no_root() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(root_of(dir.path().join("x/y").to_str().unwrap()), None);
    }

    #[test]
    fn a_repository_reports_its_branch_and_its_uncommitted_files() {
        let (_dir, root) = repository();
        fs::write(format!("{root}/f"), "one").unwrap();
        run(&root, &["add", "."]);
        run(&root, &["commit", "-q", "-m", "one"]);
        fs::write(format!("{root}/g"), "new").unwrap();

        assert_eq!(root_of(&format!("{root}/sub/missing")), Some(root.clone()));
        let status = status(&root).unwrap();
        assert_eq!(status.branch, "main");
        assert_eq!(status.upstream, None);
        assert_eq!(status.dirty, 1);
        assert!(!status.aligned());
    }

    #[test]
    fn a_branch_counts_what_it_and_its_upstream_each_lack() {
        let (_origin_dir, origin) = repository();
        fs::write(format!("{origin}/f"), "one").unwrap();
        run(&origin, &["add", "."]);
        run(&origin, &["commit", "-q", "-m", "one"]);
        let clone_dir = tempfile::tempdir().unwrap();
        let clone = fs::canonicalize(clone_dir.path()).unwrap().join("c");
        let clone = clone.to_str().unwrap().to_string();
        run(&origin, &["clone", "-q", &origin, &clone]);

        fs::write(format!("{origin}/f"), "two").unwrap();
        run(&origin, &["commit", "-q", "-am", "two"]);
        fs::write(format!("{clone}/local"), "x").unwrap();
        run(&clone, &["add", "."]);
        run(&clone, &["commit", "-q", "-m", "local"]);
        assert!(fetch(&clone));

        let status = status(&clone).unwrap();
        assert_eq!((status.ahead, status.behind), (1, 1));
        assert_eq!(status.upstream.as_deref(), Some("origin/main"));
        assert!(status.fetched.is_some());
    }

    #[test]
    fn content_the_mirror_once_committed_is_recognised_and_new_content_is_not() {
        let (_dir, root) = repository();
        fs::write(format!("{root}/f"), "old\n").unwrap();
        run(&root, &["add", "."]);
        run(&root, &["commit", "-q", "-m", "old"]);
        fs::write(format!("{root}/f"), "new\n").unwrap();
        run(&root, &["commit", "-q", "-am", "new"]);

        let outside = tempfile::tempdir().unwrap();
        let stale = outside.path().join("stale");
        let edited = outside.path().join("edited");
        fs::write(&stale, "old\n").unwrap();
        fs::write(&edited, "mine\n").unwrap();

        let tracked = format!("{root}/f");
        assert_eq!(
            held_before(
                &root,
                &[
                    (&tracked, stale.to_str().unwrap()),
                    (&tracked, edited.to_str().unwrap()),
                ]
            ),
            [true, false]
        );
    }

    #[test]
    fn content_is_held_only_by_the_path_that_committed_it() {
        let (_dir, root) = repository();
        fs::write(format!("{root}/f"), "old\n").unwrap();
        fs::write(format!("{root}/g"), "other\n").unwrap();
        run(&root, &["add", "."]);
        run(&root, &["commit", "-q", "-m", "old"]);
        fs::write(format!("{root}/f"), "new\n").unwrap();
        run(&root, &["commit", "-q", "-am", "new"]);

        let outside = tempfile::tempdir().unwrap();
        let stale = outside.path().join("stale");
        fs::write(&stale, "old\n").unwrap();
        let stale = stale.to_str().unwrap();
        let missing = outside.path().join("missing");

        let (f, g, elsewhere) = (
            format!("{root}/f"),
            format!("{root}/g"),
            "/not/in/the/repository/f".to_string(),
        );
        assert_eq!(
            held_before(
                &root,
                &[
                    (&f, stale),
                    (&g, stale),
                    (&elsewhere, stale),
                    (&f, missing.to_str().unwrap()),
                ]
            ),
            [true, false, false, false]
        );
    }

    #[test]
    fn a_path_deep_in_a_repository_and_one_in_a_repository_nested_in_it_each_find_their_own() {
        let (_dir, outer) = repository();
        let inner = format!("{outer}/vendor/inner");
        fs::create_dir_all(&inner).unwrap();
        run(&inner, &["init", "-q", "-b", "main"]);
        fs::create_dir_all(format!("{outer}/a/b")).unwrap();

        let mut roots = Roots::default();
        assert_eq!(roots.of(&format!("{outer}/a/b/file")), Some(outer.clone()));
        assert_eq!(roots.of(&format!("{inner}/x/missing")), Some(inner.clone()));
        assert_eq!(roots.of(&format!("{outer}/vendor/elsewhere")), Some(outer));
    }
}
