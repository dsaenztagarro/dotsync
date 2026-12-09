//! The mirror as a git repository: which branch it is on, how far it is from
//! its upstream, and whether a file's content is one the mirror once held.
//! Switching machines goes wrong here first: a mirror that was never pulled
//! makes a `dotsync pull` install stale files, and a `dotsync push` bury what
//! the other machine pushed. Everything is read through the git CLI; a mirror
//! that is no repository, or a machine without git, reads as nothing.

use std::fs;
use std::process::Command;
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

fn git(dir: &str, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string()
    })
}

/// The repository holding `path`, when there is one.
pub fn root_of(path: &str) -> Option<String> {
    let mut dir = path.to_string();
    while !crate::fsutil::is_dir(&dir) {
        let parent = paths::dir_name(&dir);
        if parent == dir {
            return None;
        }
        dir = parent;
    }
    git(&dir, &["rev-parse", "--show-toplevel"]).filter(|root| !root.is_empty())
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

/// Whether the content of `file` is a version the repository once committed
/// at `tracked`. A machine copy that is one is behind the mirror, never
/// ahead of it.
pub fn held_before(root: &str, tracked: &str, file: &str) -> bool {
    let Some(blob) = git(root, &["hash-object", file]) else {
        return false;
    };
    let Some(relative) = tracked.strip_prefix(&format!("{root}/")) else {
        return false;
    };
    git(
        root,
        &[
            "log",
            "-1",
            "--format=%H",
            &format!("--find-object={blob}"),
            "--",
            relative,
        ],
    )
    .is_some_and(|commit| !commit.is_empty())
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

        assert!(held_before(
            &root,
            &format!("{root}/f"),
            stale.to_str().unwrap()
        ));
        assert!(!held_before(
            &root,
            &format!("{root}/f"),
            edited.to_str().unwrap()
        ));
    }
}
