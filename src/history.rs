//! Whether the mirror's history once held a machine copy's content, the
//! answer that classifies a file both sides hold with no record of a sync.
//!
//! Asking git walks the mirror's history, a third of a second in a mirror of a
//! few thousand commits, so the answers are remembered between reads. An
//! answer is kept by repository, `HEAD` and the content's object id, and only
//! for the `HEAD` it was asked at: a new commit can hold content an old answer
//! said was never held, so a moved `HEAD` forgets the repository's answers.
//! `DOTSYNC_NO_CACHE` keeps nothing.

use std::collections::BTreeMap;
use std::fs;
use std::io;

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::paths;
use crate::repo;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Remembered {
    head: String,
    /// By the path inside the repository, then the content's object id.
    held: BTreeMap<String, BTreeMap<String, bool>>,
}

#[derive(Debug, Default)]
pub struct History {
    /// `None` keeps nothing.
    path: Option<String>,
    repos: BTreeMap<String, Remembered>,
}

impl History {
    /// The history the configuration's state directory remembers.
    pub fn of(config: &Config) -> History {
        if config.env().get("DOTSYNC_NO_CACHE").is_some() {
            return History::default();
        }
        History::load(&config.history_path())
    }

    /// A file that cannot be read remembers nothing: losing it only costs the
    /// next read a walk of the history.
    pub fn load(path: &str) -> History {
        let repos = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        History {
            path: Some(path.to_string()),
            repos,
        }
    }

    /// For each `(tracked, file)`, whether the content of `file` is a version
    /// the repository at `root` once committed at `tracked`. A machine copy
    /// that is one is behind the mirror, never ahead of it. One walk of the
    /// history answers every pair not already remembered.
    pub fn held_before(&mut self, root: &str, pairs: &[(&str, &str)]) -> Vec<bool> {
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
        let blobs = repo::blobs_of(
            root,
            &asked.iter().map(|(_, _, file)| *file).collect::<Vec<_>>(),
        );
        let mut known = self.remembered(root);

        let unknown: Vec<&str> = asked
            .iter()
            .zip(&blobs)
            .filter(|((_, relative, _), blob)| {
                blob.as_ref().is_some_and(|blob| {
                    !known.as_ref().is_some_and(|known| {
                        known
                            .held
                            .get(*relative)
                            .is_some_and(|ids| ids.contains_key(blob))
                    })
                })
            })
            .map(|((_, relative, _), _)| *relative)
            .collect();
        let walked = if unknown.is_empty() {
            Default::default()
        } else {
            repo::blobs_held(root, &unknown)
        };

        let mut learned = false;
        for ((at, relative, _), blob) in asked.iter().zip(blobs) {
            let Some(blob) = blob else { continue };
            let remembered = known
                .as_ref()
                .and_then(|known| known.held.get(*relative)?.get(&blob).copied());
            held[*at] = match remembered {
                Some(answer) => answer,
                None => {
                    let answer = walked.get(*relative).is_some_and(|ids| ids.contains(&blob));
                    if let Some(known) = known.as_mut() {
                        known
                            .held
                            .entry(relative.to_string())
                            .or_default()
                            .insert(blob, answer);
                        learned = true;
                    }
                    answer
                }
            };
        }
        if learned {
            // A cache that cannot be written only costs the next read a walk.
            let _ = self.save();
        }
        held
    }

    /// The answers remembered for `root` at its current `HEAD`, emptied when
    /// `HEAD` has moved; `None` when nothing is kept or `HEAD` is unknown.
    fn remembered(&mut self, root: &str) -> Option<&mut Remembered> {
        self.path.as_ref()?;
        let head = repo::head(root)?;
        let remembered = self.repos.entry(root.to_string()).or_default();
        if remembered.head != head {
            *remembered = Remembered {
                head,
                held: BTreeMap::new(),
            };
        }
        Some(remembered)
    }

    fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        fs::create_dir_all(paths::dir_name(path))?;
        let tmp = format!("{path}.tmp.{}", std::process::id());
        fs::write(&tmp, serde_json::to_string(&self.repos)?)?;
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::tests::{repository, run};

    struct Mirror {
        _dir: tempfile::TempDir,
        root: String,
        outside: tempfile::TempDir,
    }

    impl Mirror {
        /// A repository whose `f` was committed as `old`, then as `new`.
        fn new() -> Mirror {
            let (dir, root) = repository();
            fs::write(format!("{root}/f"), "old\n").unwrap();
            fs::write(format!("{root}/g"), "other\n").unwrap();
            run(&root, &["add", "."]);
            run(&root, &["commit", "-q", "-m", "old"]);
            fs::write(format!("{root}/f"), "new\n").unwrap();
            run(&root, &["commit", "-q", "-am", "new"]);
            Mirror {
                _dir: dir,
                root,
                outside: tempfile::tempdir().unwrap(),
            }
        }

        /// A machine copy holding `content`.
        fn copy(&self, name: &str, content: &str) -> String {
            let path = self.outside.path().join(name);
            fs::write(&path, content).unwrap();
            path.to_str().unwrap().to_string()
        }

        fn tracked(&self, name: &str) -> String {
            format!("{}/{name}", self.root)
        }

        fn cache(&self) -> String {
            self.outside
                .path()
                .join("state/history.json")
                .to_str()
                .unwrap()
                .to_string()
        }

        fn commit(&self, name: &str, content: &str) {
            fs::write(self.tracked(name), content).unwrap();
            run(&self.root, &["commit", "-q", "-am", content]);
        }
    }

    #[test]
    fn content_the_mirror_once_committed_is_recognised_and_new_content_is_not() {
        let mirror = Mirror::new();
        let (stale, edited) = (
            mirror.copy("stale", "old\n"),
            mirror.copy("edited", "mine\n"),
        );
        let f = mirror.tracked("f");
        assert_eq!(
            History::default().held_before(&mirror.root, &[(&f, &stale), (&f, &edited)]),
            [true, false]
        );
    }

    #[test]
    fn content_is_held_only_by_the_path_that_committed_it() {
        let mirror = Mirror::new();
        let stale = mirror.copy("stale", "old\n");
        let missing = mirror.outside.path().join("missing");
        let (f, g) = (mirror.tracked("f"), mirror.tracked("g"));
        assert_eq!(
            History::default().held_before(
                &mirror.root,
                &[
                    (&f, &stale),
                    (&g, &stale),
                    ("/not/in/the/repository/f", &stale),
                    (&f, missing.to_str().unwrap()),
                ]
            ),
            [true, false, false, false]
        );
    }

    #[test]
    fn an_answer_remembered_at_the_same_head_is_given_without_walking_the_history() {
        let mirror = Mirror::new();
        let mine = mirror.copy("mine", "mine\n");
        let f = mirror.tracked("f");
        let cache = mirror.cache();
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &mine)]),
            [false]
        );

        // Git says never held; a remembered answer that says held wins, which
        // only happens when the answer is read back instead of walked again.
        let planted = fs::read_to_string(&cache).unwrap().replace("false", "true");
        fs::write(&cache, planted).unwrap();
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &mine)]),
            [true]
        );
    }

    #[test]
    fn a_new_commit_is_asked_of_git_again_never_answered_from_the_old_head() {
        let mirror = Mirror::new();
        let mine = mirror.copy("mine", "mine\n");
        let f = mirror.tracked("f");
        let cache = mirror.cache();
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &mine)]),
            [false]
        );

        mirror.commit("f", "mine\n");
        mirror.commit("f", "newer\n");
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &mine)]),
            [true]
        );
    }

    #[test]
    fn a_machine_copy_that_changed_is_asked_of_git_again_at_the_same_head() {
        let mirror = Mirror::new();
        let copy = mirror.copy("copy", "mine\n");
        let f = mirror.tracked("f");
        let cache = mirror.cache();
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &copy)]),
            [false]
        );

        fs::write(&copy, "old\n").unwrap();
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &copy)]),
            [true]
        );
    }

    #[test]
    fn a_history_that_keeps_nothing_writes_nothing() {
        let mirror = Mirror::new();
        let stale = mirror.copy("stale", "old\n");
        let f = mirror.tracked("f");
        History::default().held_before(&mirror.root, &[(&f, &stale)]);
        assert!(!std::path::Path::new(&mirror.cache()).exists());
    }

    #[test]
    fn a_cache_that_cannot_be_read_remembers_nothing_and_is_written_anew() {
        let mirror = Mirror::new();
        let cache = mirror.cache();
        fs::create_dir_all(paths::dir_name(&cache)).unwrap();
        fs::write(&cache, "not json").unwrap();
        let stale = mirror.copy("stale", "old\n");
        let f = mirror.tracked("f");
        assert_eq!(
            History::load(&cache).held_before(&mirror.root, &[(&f, &stale)]),
            [true]
        );
        assert!(History::load(&cache).repos.contains_key(&mirror.root));
    }
}
