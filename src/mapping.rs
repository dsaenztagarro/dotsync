//! A mapping: one source path synced to one destination path, with its
//! `force`, `only`, `ignore` and hooks, and the path predicates the diff and
//! the transfer rely on. The predicates reproduce the Ruby original, quirks
//! included, because they decide which files a configuration moves.

use std::fs;
use std::path::Path;

use crate::fnmatch::{fnmatch, has_glob_meta};
use crate::fsutil::{exists, is_dir, is_file};
use crate::paths::{self, Env};
use crate::repo;

/// Why a mapping is skipped this run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalidity {
    /// A variable in its paths is not set, so the path it names is not the
    /// one that was meant.
    VarUnset(Vec<String>),
    PathsSame,
    PathsNested,
    SrcMissing,
    /// A file on one side and a directory on the other.
    KindsDiffer,
    /// A push to a mirror folder that is not there, with no repository around
    /// it: a mirror not cloned yet, most likely.
    MirrorMissing,
}

impl Invalidity {
    /// The reason and the fix, as every surface words them.
    pub fn words(&self) -> (String, &'static str) {
        match self {
            Invalidity::VarUnset(names) => (
                format!(
                    "{} not set",
                    names
                        .iter()
                        .map(|name| format!("${name}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "export it, or define it under [vars]",
            ),
            Invalidity::SrcMissing => (
                "source does not exist".to_string(),
                "check config or pull first",
            ),
            Invalidity::KindsDiffer => (
                "one side is a file and the other a directory".to_string(),
                "check config",
            ),
            Invalidity::MirrorMissing => (
                "destination folder does not exist, and no git repository holds it".to_string(),
                "clone the mirror, or create the folder",
            ),
            Invalidity::PathsSame => (
                "source and destination are the same".to_string(),
                "check config",
            ),
            Invalidity::PathsNested => (
                "source and destination are nested".to_string(),
                "check config",
            ),
        }
    }
}

/// The base path of each `[sync]` shorthand on the machine side, which keys
/// the manifest a pull keeps for an `only` mapping.
const SHORTHAND_LOCAL_BASES: &[(&str, &str)] = &[
    ("home", "$HOME"),
    ("xdg_config", "$XDG_CONFIG_HOME"),
    ("xdg_data", "$XDG_DATA_HOME"),
    ("xdg_cache", "$XDG_CACHE_HOME"),
    ("xdg_bin", "$XDG_BIN_HOME"),
];

#[derive(Debug, Clone, Default)]
pub struct Attributes {
    pub src: String,
    pub dest: String,
    pub ignore: Vec<String>,
    pub only: Vec<String>,
    pub force: bool,
    pub hooks: Vec<String>,
    pub sync_type: Option<String>,
    /// The destination is the mirror's side, which a sync never founds.
    pub to_mirror: bool,
}

#[derive(Debug, Clone)]
pub struct Mapping {
    attrs: Attributes,
    src: String,
    dest: String,
    ignores: Vec<String>,
    only: Vec<String>,
    unset: Vec<String>,
    manifest_base: Option<String>,
    env: Env,
}

impl Mapping {
    pub fn new(attrs: Attributes, env: &Env) -> Mapping {
        let src = paths::sanitize_path(&attrs.src, env);
        let dest = paths::sanitize_path(&attrs.dest, env);
        // A filter entry is held as the path inside the mapping, whichever side
        // it is read on, so no character of a root is taken for a glob.
        let inside = |entries: &[String]| -> Vec<String> {
            entries
                .iter()
                .map(|entry| paths::clean(&format!("/{entry}")))
                .collect()
        };
        let mut unset = paths::unset_vars(&attrs.src, env);
        for name in paths::unset_vars(&attrs.dest, env) {
            if !unset.contains(&name) {
                unset.push(name);
            }
        }
        let manifest_base = attrs.sync_type.as_deref().and_then(|kind| {
            SHORTHAND_LOCAL_BASES
                .iter()
                .find(|(name, _)| *name == kind)
                .map(|(_, base)| paths::sanitize_path(base, env))
        });
        Mapping {
            ignores: inside(&attrs.ignore),
            only: inside(&attrs.only),
            src,
            dest,
            unset,
            manifest_base,
            attrs,
            env: env.clone(),
        }
    }

    pub fn src(&self) -> &str {
        &self.src
    }
    pub fn dest(&self) -> &str {
        &self.dest
    }
    pub fn original_src(&self) -> &str {
        &self.attrs.src
    }
    pub fn original_dest(&self) -> &str {
        &self.attrs.dest
    }
    pub fn original_ignores(&self) -> &[String] {
        &self.attrs.ignore
    }
    pub fn original_only(&self) -> &[String] {
        &self.attrs.only
    }
    pub fn force(&self) -> bool {
        self.attrs.force
    }
    pub fn hooks(&self) -> &[String] {
        &self.attrs.hooks
    }
    pub fn has_hooks(&self) -> bool {
        !self.attrs.hooks.is_empty()
    }
    pub fn has_inclusions(&self) -> bool {
        !self.attrs.only.is_empty()
    }
    pub fn has_ignores(&self) -> bool {
        !self.attrs.ignore.is_empty()
    }
    pub fn env(&self) -> &Env {
        &self.env
    }

    /// `src → dest` as the configuration writes them.
    pub fn label(&self) -> String {
        format!("{} → {}", self.attrs.src, self.attrs.dest)
    }

    /// The key of the manifest a pull keeps for a shorthand mapping.
    pub fn manifest_key(&self) -> Option<String> {
        let kind = self.attrs.sync_type.as_deref()?;
        let Some(base) = &self.manifest_base else {
            return Some(kind.to_string());
        };
        match self.dest.strip_prefix(&format!("{base}/")) {
            Some(subpath) => Some(format!("{kind}--{subpath}")),
            None => Some(kind.to_string()),
        }
    }

    pub fn valid(&self) -> bool {
        self.invalidity().is_none()
    }

    /// Distinctness and nesting are judged before existence, so two paths that
    /// are the same never read as a missing one.
    pub fn invalidity(&self) -> Option<Invalidity> {
        if !self.unset.is_empty() {
            return Some(Invalidity::VarUnset(self.unset.clone()));
        }
        if self.src == self.dest {
            return Some(Invalidity::PathsSame);
        }
        // Judged by the real paths too: a root that is a link is followed, and
        // `force` would remove a source that its destination holds.
        let nested =
            |a: &str, b: &str| paths::is_parent_or_same(a, b) || paths::is_parent_or_same(b, a);
        let (src, dest) = (real_path(&self.src), real_path(&self.dest));
        if nested(&self.src, &self.dest) || (src != dest && nested(&src, &dest)) {
            return Some(Invalidity::PathsNested);
        }
        if !exists(&self.src) {
            return Some(Invalidity::SrcMissing);
        }
        if !exists(&self.dest) {
            // A file going into a folder that is there founds nothing, and a
            // home folder kept in git is not the mirror's repository.
            let founds_nothing = is_file(&self.src) && is_dir(&paths::dir_name(&self.dest));
            let cloned = repo::nearest_holding_git(&dest)
                .is_some_and(|holder| self.env.home().map(|home| real_path(&home)) != Some(holder));
            let refused = self.attrs.to_mirror && !founds_nothing && !cloned;
            return refused.then_some(Invalidity::MirrorMissing);
        }
        let alike = (is_dir(&self.src) && is_dir(&self.dest))
            || (is_file(&self.src) && is_file(&self.dest));
        (!alike).then_some(Invalidity::KindsDiffer)
    }

    /// `path`, on either side, as the path inside the mapping; `/` is its root.
    fn inside<'a>(&self, path: &'a str) -> &'a str {
        [&self.src, &self.dest]
            .into_iter()
            .filter_map(|root| path.strip_prefix(root.as_str()))
            .find(|rel| rel.is_empty() || rel.starts_with('/'))
            .map_or(path, |rel| if rel.is_empty() { "/" } else { rel })
    }

    /// Whether `path` is inside an `only` entry.
    pub fn include(&self, path: &str) -> bool {
        let path = self.inside(path);
        !self.has_inclusions() || path == "/" || self.only.iter().any(|only| covers(only, path))
    }

    /// Whether `path` is inside an `only` entry or an ancestor of one, so a
    /// walk descends into the parents of an included file.
    pub fn bidirectional_include(&self, path: &str) -> bool {
        self.include(path)
            || self
                .only
                .iter()
                .any(|only| inclusion_is_ancestor(self.inside(path), only))
    }

    /// Whether an `ignore` entry takes in `path` or a folder it is in. A
    /// sibling that only shares an entry's prefix is not taken in.
    pub fn ignore(&self, path: &str) -> bool {
        let path = self.inside(path);
        Path::new(path)
            .ancestors()
            .filter_map(Path::to_str)
            .filter(|above| *above != "/")
            .any(|above| self.ignores.iter().any(|ignore| covers(ignore, above)))
    }

    pub fn skip(&self, path: &str) -> bool {
        self.ignore(path) || !self.include(path)
    }

    /// Whether neither `path` nor anything under it belongs to this mapping,
    /// so a walk of either side leaves it out whole.
    pub fn outside(&self, path: &str) -> bool {
        self.ignore(path) || !self.bidirectional_include(path)
    }

    /// The single-file mapping for `path` under the source, which is what a
    /// watch event and a one-file sync transfer. The `only` filter is dropped:
    /// the path was already chosen.
    pub fn apply_to(&self, path: &str) -> Mapping {
        let rel = match path.strip_prefix(&format!("{}/", self.src)) {
            Some(rel) => rel,
            None => path.trim_start_matches('/'),
        };
        Mapping::new(
            Attributes {
                src: paths::join(&self.attrs.src, rel),
                dest: paths::join(&self.attrs.dest, rel),
                force: self.attrs.force,
                ignore: self.attrs.ignore.clone(),
                ..Attributes::default()
            },
            &self.env,
        )
    }

    /// The same mapping with no hooks to run.
    pub fn without_hooks(mut self) -> Mapping {
        self.attrs.hooks.clear();
        self
    }

    /// The same mapping with its two sides exchanged, which is the other
    /// direction of a two-way sync.
    pub fn reversed(&self) -> Mapping {
        Mapping::new(
            Attributes {
                src: self.attrs.dest.clone(),
                dest: self.attrs.src.clone(),
                to_mirror: !self.attrs.to_mirror,
                ..self.attrs.clone()
            },
            &self.env,
        )
    }
}

/// `path` with every link in it resolved, down to the last folder that is
/// there; what does not exist yet follows as written.
fn real_path(path: &str) -> String {
    let path = Path::new(path);
    path.ancestors()
        .find_map(|above| {
            let real = fs::canonicalize(above).ok()?;
            let rest = path.strip_prefix(above).ok()?;
            Some(paths::join(
                &real.to_string_lossy(),
                &rest.to_string_lossy(),
            ))
        })
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Whether a filter `entry`, a path or a glob, takes in `path`.
fn covers(entry: &str, path: &str) -> bool {
    paths::is_parent_or_same(entry, path) || (has_glob_meta(entry) && fnmatch(entry, path))
}

fn inclusion_is_ancestor(path: &str, inclusion: &str) -> bool {
    if has_glob_meta(inclusion) {
        return paths::is_parent_or_same(path, &paths::dir_name(inclusion));
    }
    paths::is_parent_or_same(path, inclusion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct Tree {
        dir: TempDir,
    }

    impl Tree {
        fn new() -> Tree {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("src")).unwrap();
            fs::create_dir_all(dir.path().join("dest")).unwrap();
            Tree { dir }
        }
        fn path(&self, rel: &str) -> String {
            let root = fs::canonicalize(self.dir.path()).unwrap();
            format!("{}/{rel}", root.to_str().unwrap())
        }
        fn env(&self) -> Env {
            Env::fixed([("HOME", self.path("home")), ("ROOT", self.path(""))])
        }
        fn mapping(&self, only: &[&str], ignore: &[&str]) -> Mapping {
            Mapping::new(
                Attributes {
                    src: self.path("src"),
                    dest: self.path("dest"),
                    only: only.iter().map(|s| s.to_string()).collect(),
                    ignore: ignore.iter().map(|s| s.to_string()).collect(),
                    ..Attributes::default()
                },
                &self.env(),
            )
        }
    }

    #[test]
    fn two_directories_that_exist_are_a_valid_mapping() {
        let tree = Tree::new();
        assert_eq!(tree.mapping(&[], &[]).invalidity(), None);
    }

    #[test]
    fn a_file_is_valid_before_its_first_sync() {
        let tree = Tree::new();
        fs::write(tree.dir.path().join("src/f"), "x").unwrap();
        let mapping = Mapping::new(
            Attributes {
                src: tree.path("src/f"),
                dest: tree.path("dest/f"),
                ..Attributes::default()
            },
            &tree.env(),
        );
        assert!(mapping.valid());
    }

    #[test]
    fn the_same_path_on_both_sides_is_judged_before_existence() {
        let tree = Tree::new();
        let mapping = Mapping::new(
            Attributes {
                src: tree.path("nope"),
                dest: tree.path("nope"),
                ..Attributes::default()
            },
            &tree.env(),
        );
        assert_eq!(mapping.invalidity(), Some(Invalidity::PathsSame));
    }

    #[test]
    fn a_destination_inside_its_source_is_nested() {
        let tree = Tree::new();
        let mapping = Mapping::new(
            Attributes {
                src: tree.path("src"),
                dest: tree.path("src/inner"),
                ..Attributes::default()
            },
            &tree.env(),
        );
        assert_eq!(mapping.invalidity(), Some(Invalidity::PathsNested));
    }

    #[test]
    fn a_missing_destination_is_valid_and_a_missing_source_or_a_file_meeting_a_directory_is_not() {
        let tree = Tree::new();
        fs::write(tree.dir.path().join("src/f"), "x").unwrap();
        let invalidity = |src: &str, dest: &str| {
            Mapping::new(
                Attributes {
                    src: tree.path(src),
                    dest: tree.path(dest),
                    ..Attributes::default()
                },
                &tree.env(),
            )
            .invalidity()
        };
        assert_eq!(invalidity("src", "new/dest"), None);
        assert_eq!(invalidity("src/f", "new/dest/f"), None);
        assert_eq!(invalidity("gone", "dest"), Some(Invalidity::SrcMissing));
        assert_eq!(invalidity("src/f", "dest"), Some(Invalidity::KindsDiffer));
        assert_eq!(invalidity("dest", "src/f"), Some(Invalidity::KindsDiffer));
    }

    #[test]
    fn a_push_never_founds_a_mirror_that_is_not_there() {
        let tree = Tree::new();
        let invalidity = |dest: &str, to_mirror: bool| {
            Mapping::new(
                Attributes {
                    src: tree.path("src"),
                    dest: tree.path(dest),
                    to_mirror,
                    ..Attributes::default()
                },
                &tree.env(),
            )
            .invalidity()
        };
        let missing = Some(Invalidity::MirrorMissing);
        assert_eq!(invalidity("dotfiles/config/nvim", true), missing);
        assert_eq!(invalidity("dotfiles/config/nvim", false), None, "a pull");
        assert_eq!(
            invalidity("dotfiles", true),
            missing,
            "the clone goes there"
        );
        fs::create_dir_all(tree.path("dotfiles/.git")).unwrap();
        assert_eq!(invalidity("dotfiles/config/nvim", true), None, "cloned");
        fs::create_dir_all(tree.path("dotfiles/mac")).unwrap();
        std::os::unix::fs::symlink(tree.path("dotfiles/mac"), tree.path("dot")).unwrap();
        assert_eq!(invalidity("dot/nvim", true), None, "a link into the clone");
        let home = tree.env().home().unwrap();
        fs::create_dir_all(format!("{home}/.git")).unwrap();
        let in_home = Mapping::new(
            Attributes {
                src: tree.path("src"),
                dest: format!("{home}/other/nvim"),
                to_mirror: true,
                ..Attributes::default()
            },
            &tree.env(),
        );
        assert_eq!(in_home.invalidity(), missing, "a home folder kept in git");
    }

    #[test]
    fn a_path_naming_an_unset_variable_is_invalid_and_names_the_variable() {
        let tree = Tree::new();
        let mapping = Mapping::new(
            Attributes {
                src: "$ROOT/src".to_string(),
                dest: "$NOT_SET_ANYWHERE/dest".to_string(),
                ..Attributes::default()
            },
            &tree.env(),
        );
        assert_eq!(
            mapping.invalidity(),
            Some(Invalidity::VarUnset(vec!["NOT_SET_ANYWHERE".to_string()]))
        );
    }

    #[test]
    fn with_no_only_every_path_is_included() {
        let tree = Tree::new();
        let mapping = tree.mapping(&[], &[]);
        assert!(mapping.include(&tree.path("src/anything")));
        assert!(mapping.bidirectional_include(&tree.path("src/a/b")));
    }

    #[test]
    fn an_only_entry_includes_itself_and_what_is_under_it_on_either_side() {
        let tree = Tree::new();
        let mapping = tree.mapping(&["conf/app"], &[]);
        assert!(mapping.include(&tree.path("src/conf/app")));
        assert!(mapping.include(&tree.path("src/conf/app/x.toml")));
        assert!(mapping.include(&tree.path("dest/conf/app/x.toml")));
        assert!(!mapping.include(&tree.path("src/conf/application")));
        assert!(!mapping.include(&tree.path("src/conf")));
    }

    #[test]
    fn a_walk_descends_into_the_ancestors_of_an_only_entry() {
        let tree = Tree::new();
        let mapping = tree.mapping(&["conf/app/x.toml"], &[]);
        assert!(mapping.bidirectional_include(&tree.path("src/conf")));
        assert!(mapping.bidirectional_include(&tree.path("src/conf/app")));
        assert!(!mapping.bidirectional_include(&tree.path("src/other")));
        assert!(mapping.outside(&tree.path("src/other")));
    }

    #[test]
    fn an_only_pattern_is_a_glob_whose_star_crosses_directories() {
        let tree = Tree::new();
        let mapping = tree.mapping(&["lua/*.lua"], &[]);
        assert!(mapping.include(&tree.path("src/lua/a/b.lua")));
        assert!(!mapping.include(&tree.path("src/lua/a/b.vim")));
        assert!(mapping.bidirectional_include(&tree.path("src/lua")));
    }

    #[test]
    fn an_ignore_entry_covers_what_is_under_it_and_no_sibling_sharing_its_prefix() {
        let tree = Tree::new();
        let mapping = tree.mapping(&[], &["cache"]);
        assert!(mapping.ignore(&tree.path("src/cache/x")));
        assert!(!mapping.ignore(&tree.path("src/cachefoo")));
        assert!(!mapping.ignore(&tree.path("src/other")));
        assert!(mapping.skip(&tree.path("dest/cache")));
    }

    #[test]
    fn a_shorthand_under_its_base_keys_its_manifest_by_the_path_beneath() {
        let tree = Tree::new();
        let env = Env::fixed([
            ("HOME", tree.path("home")),
            ("XDG_CONFIG_HOME", tree.path("cfg")),
            ("MIRROR", tree.path("mirror")),
        ]);
        let keyed = |dest: &str| {
            Mapping::new(
                Attributes {
                    src: "$MIRROR/x".to_string(),
                    dest: dest.to_string(),
                    sync_type: Some("xdg_config".to_string()),
                    ..Attributes::default()
                },
                &env,
            )
            .manifest_key()
        };
        assert_eq!(keyed("$XDG_CONFIG_HOME"), Some("xdg_config".to_string()));
        assert_eq!(
            keyed("$XDG_CONFIG_HOME/nvim/lua"),
            Some("xdg_config--nvim/lua".to_string())
        );
        assert_eq!(tree.mapping(&[], &[]).manifest_key(), None);
    }

    #[test]
    fn the_mapping_for_one_file_keeps_force_and_ignore_and_drops_only() {
        let tree = Tree::new();
        let mapping = tree.mapping(&["a"], &["b"]);
        let one = mapping.apply_to(&tree.path("src/a/f.txt"));
        assert_eq!(one.src(), tree.path("src/a/f.txt"));
        assert_eq!(one.dest(), tree.path("dest/a/f.txt"));
        assert!(!one.has_inclusions());
        assert!(one.has_ignores());
    }

    #[test]
    fn reversing_a_mapping_exchanges_its_sides_and_keeps_its_filters() {
        let tree = Tree::new();
        let reversed = tree.mapping(&["a"], &[]).reversed();
        assert_eq!(reversed.src(), tree.path("dest"));
        assert_eq!(reversed.dest(), tree.path("src"));
        assert!(reversed.include(&tree.path("src/a/x")));
    }
}
