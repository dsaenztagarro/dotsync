//! The read side of a sync: what applying a mapping would change at its
//! destination. One walk of the source builds an index and finds what is new
//! or different, pruning subtrees `only` excludes; a `force` mapping walks
//! the destination once more to find what the source lacks. The engine
//! computes and renders nothing.

use std::collections::HashSet;
use std::fs;
use std::io;

use crate::fsutil::{self, Walk, exists, files_differ, is_dir, is_file};
use crate::mapping::Mapping;
use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Added,
    Modified,
    Removed,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Added => "added",
            Kind::Modified => "modified",
            Kind::Removed => "removed",
        }
    }
}

/// One pending change at a mapping's destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: Kind,
    /// The path beneath the mapping's roots; empty for a file mapping.
    pub rel: String,
    /// The destination as the configuration writes it, variables unexpanded.
    pub display: String,
    /// The resolved source path. A removed file has none on disk.
    pub src: String,
    /// The resolved destination path.
    pub dest: String,
    /// An added directory, as distinct from an added file.
    pub directory: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    pub changes: Vec<Change>,
}

impl Diff {
    pub fn any(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Change> {
        self.changes
            .iter()
            .filter(move |change| change.kind == kind)
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.of(kind).count()
    }

    pub fn displays(&self, kind: Kind) -> Vec<String> {
        self.of(kind).map(|change| change.display.clone()).collect()
    }
}

pub fn diff(mapping: &Mapping) -> io::Result<Diff> {
    if mapping.directories() {
        diff_directories(mapping)
    } else if mapping.files() {
        diff_files(mapping)
    } else {
        Ok(Diff::default())
    }
}

fn diff_directories(mapping: &Mapping) -> io::Result<Diff> {
    let (src, dest) = (mapping.src(), mapping.dest());
    let mut source_index: HashSet<String> = HashSet::new();
    let mut found: Vec<(Kind, String, bool)> = Vec::new();

    fsutil::walk(src, &mut |path, directory| {
        if !mapping.bidirectional_include(path) {
            return Ok(if directory {
                Walk::SkipDir
            } else {
                Walk::Continue
            });
        }
        source_index.insert(path.to_string());
        let rel = rel_path(src, path);
        let dest_path = paths::join(dest, &rel);
        if let (Ok(from), Ok(to)) = (fs::read_link(path), fs::read_link(&dest_path)) {
            // Two links are compared as links, wherever they lead.
            if from != to {
                found.push((Kind::Modified, rel, false));
            }
        } else if !exists(&dest_path) {
            found.push((Kind::Added, rel, is_dir(path)));
        } else if is_file(path) && (!is_file(&dest_path) || files_differ(path, &dest_path)?) {
            found.push((Kind::Modified, rel, false));
        }
        Ok(Walk::Continue)
    })?;

    if mapping.force() && exists(dest) {
        fsutil::walk(dest, &mut |path, directory| {
            let rel = rel_path(dest, path);
            if rel.is_empty() {
                return Ok(Walk::Continue);
            }
            let src_path = paths::join(src, &rel);
            if directory && mapping.should_prune_directory(&src_path) {
                return Ok(Walk::SkipDir);
            }
            if !mapping.skip(&src_path) && !source_index.contains(&src_path) {
                found.push((Kind::Removed, rel, directory));
            }
            Ok(Walk::Continue)
        })?;
    }

    let ignores = mapping.original_ignores();
    let mut changes: Vec<Change> = found
        .into_iter()
        .filter(|(_, rel, _)| !ignored(rel, ignores))
        .map(|(kind, rel, directory)| Change {
            kind,
            display: paths::join(mapping.original_dest(), &rel),
            src: paths::join(src, &rel),
            dest: paths::join(dest, &rel),
            rel,
            directory,
        })
        .collect();
    changes.sort_by_key(|change| change.kind);
    Ok(Diff { changes })
}

fn diff_files(mapping: &Mapping) -> io::Result<Diff> {
    let kind = if mapping.file_present_in_src_only() {
        Kind::Added
    } else if mapping.file_changed()? {
        Kind::Modified
    } else {
        return Ok(Diff::default());
    };
    Ok(Diff {
        changes: vec![Change {
            kind,
            rel: String::new(),
            display: mapping.original_dest().to_string(),
            src: mapping.src().to_string(),
            dest: mapping.dest().to_string(),
            directory: false,
        }],
    })
}

fn rel_path(base: &str, path: &str) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .trim_start_matches('/')
        .to_string()
}

/// Boundary-aware, unlike `Mapping::ignore`: an entry ignores itself and what
/// is inside it, never a sibling that shares its prefix.
fn ignored(rel: &str, ignores: &[String]) -> bool {
    ignores
        .iter()
        .any(|ignore| rel == ignore || rel.starts_with(&format!("{ignore}/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::Attributes;
    use crate::paths::Env;

    struct Tree {
        _dir: tempfile::TempDir,
        root: String,
    }

    impl Tree {
        fn new() -> Tree {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path())
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            fs::create_dir_all(format!("{root}/src")).unwrap();
            fs::create_dir_all(format!("{root}/dest")).unwrap();
            Tree { _dir: dir, root }
        }
        fn write(&self, rel: &str, content: &str) {
            let path = format!("{}/{rel}", self.root);
            fs::create_dir_all(paths::dir_name(&path)).unwrap();
            fs::write(path, content).unwrap();
        }
        fn mapping(&self, attrs: Attributes) -> Mapping {
            Mapping::new(
                Attributes {
                    src: "$ROOT/src".to_string(),
                    dest: "$ROOT/dest".to_string(),
                    ..attrs
                },
                &Env::fixed([("ROOT", self.root.clone())]),
            )
        }
        fn diff(&self, attrs: Attributes) -> Diff {
            diff(&self.mapping(attrs)).unwrap()
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_file_only_the_source_has_is_added_and_named_in_the_written_destination() {
        let tree = Tree::new();
        tree.write("src/new.txt", "x");
        let diff = tree.diff(Attributes::default());
        assert_eq!(diff.displays(Kind::Added), ["$ROOT/dest/new.txt"]);
        assert_eq!(diff.changes[0].dest, format!("{}/dest/new.txt", tree.root));
        assert_eq!(diff.changes[0].src, format!("{}/src/new.txt", tree.root));
    }

    #[test]
    fn a_new_folder_is_added_with_each_file_inside_it() {
        let tree = Tree::new();
        tree.write("src/dir/f", "x");
        let diff = tree.diff(Attributes::default());
        assert_eq!(
            diff.displays(Kind::Added),
            ["$ROOT/dest/dir", "$ROOT/dest/dir/f"]
        );
        assert!(diff.changes[0].directory);
    }

    #[test]
    fn a_file_whose_content_differs_is_modified_and_an_equal_one_is_nothing() {
        let tree = Tree::new();
        tree.write("src/a", "new");
        tree.write("dest/a", "old");
        tree.write("src/b", "same");
        tree.write("dest/b", "same");
        let diff = tree.diff(Attributes::default());
        assert_eq!(diff.displays(Kind::Modified), ["$ROOT/dest/a"]);
        assert_eq!(diff.changes.len(), 1);
    }

    #[test]
    fn a_file_only_the_destination_has_is_removed_only_under_force() {
        let tree = Tree::new();
        tree.write("dest/stale", "x");
        assert!(!tree.diff(Attributes::default()).any());
        let forced = tree.diff(Attributes {
            force: true,
            ..Attributes::default()
        });
        assert_eq!(forced.displays(Kind::Removed), ["$ROOT/dest/stale"]);
    }

    #[test]
    fn only_narrows_what_is_added_and_what_force_removes() {
        let tree = Tree::new();
        tree.write("src/keep/a", "x");
        tree.write("src/other/b", "x");
        tree.write("dest/keep/stale", "x");
        tree.write("dest/other/stale", "x");
        let diff = tree.diff(Attributes {
            only: strings(&["keep"]),
            force: true,
            ..Attributes::default()
        });
        assert_eq!(diff.displays(Kind::Added), ["$ROOT/dest/keep/a"]);
        assert_eq!(diff.displays(Kind::Removed), ["$ROOT/dest/keep/stale"]);
    }

    #[test]
    fn ignore_drops_an_entry_and_what_is_inside_it_never_a_sibling_sharing_its_prefix() {
        let tree = Tree::new();
        tree.write("src/cache/x", "x");
        tree.write("src/cachet", "x");
        let diff = tree.diff(Attributes {
            ignore: strings(&["cache"]),
            ..Attributes::default()
        });
        assert_eq!(diff.displays(Kind::Added), ["$ROOT/dest/cachet"]);
    }

    #[test]
    fn force_leaves_an_ignored_destination_file_alone() {
        let tree = Tree::new();
        tree.write("dest/secrets/key", "x");
        tree.write("dest/stale", "x");
        let diff = tree.diff(Attributes {
            ignore: strings(&["secrets"]),
            force: true,
            ..Attributes::default()
        });
        assert_eq!(diff.displays(Kind::Removed), ["$ROOT/dest/stale"]);
    }

    #[test]
    fn a_file_mapping_is_added_before_its_first_sync_and_modified_when_it_differs() {
        let tree = Tree::new();
        tree.write("src/f", "new");
        let file = |tree: &Tree| {
            Mapping::new(
                Attributes {
                    src: "$ROOT/src/f".to_string(),
                    dest: "$ROOT/dest/f".to_string(),
                    ..Attributes::default()
                },
                &Env::fixed([("ROOT", tree.root.clone())]),
            )
        };
        assert_eq!(
            diff(&file(&tree)).unwrap().displays(Kind::Added),
            ["$ROOT/dest/f"]
        );
        tree.write("dest/f", "old");
        assert_eq!(
            diff(&file(&tree)).unwrap().displays(Kind::Modified),
            ["$ROOT/dest/f"]
        );
        tree.write("dest/f", "new");
        assert!(!diff(&file(&tree)).unwrap().any());
    }

    #[test]
    fn changes_are_grouped_added_then_modified_then_removed() {
        let tree = Tree::new();
        tree.write("src/a", "1");
        tree.write("dest/a", "2");
        tree.write("src/z", "new");
        tree.write("dest/gone", "x");
        let kinds: Vec<Kind> = tree
            .diff(Attributes {
                force: true,
                ..Attributes::default()
            })
            .changes
            .iter()
            .map(|change| change.kind)
            .collect();
        assert_eq!(kinds, [Kind::Added, Kind::Modified, Kind::Removed]);
    }
}
