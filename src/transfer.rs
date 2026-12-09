//! The write side of a sync. A file is copied to a temporary name beside its
//! destination and renamed over it, so an interrupted run never leaves half a
//! file; symlinks are recreated, never followed; a directory is never
//! replaced by a file or the reverse.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use crate::error::TransferError;
use crate::fsutil::{self, Walk, dir_is_empty, is_dir, is_file, is_symlink};
use crate::mapping::Mapping;
use crate::paths;

type Result<T> = std::result::Result<T, TransferError>;

/// Applies `mapping`. Under `force`, `removals` are the destination paths to
/// delete; `None` scans the destination for what the source lacks instead,
/// which is what a backup's own transfer does.
pub fn run(mapping: &Mapping, removals: Option<&[String]>) -> Result<()> {
    let (src, dest) = (mapping.src(), mapping.dest());
    if is_file(src) {
        if !is_symlink(dest) && is_dir(dest) && paths::base_name(dest) == paths::base_name(src) {
            return Err(TransferError::TypeConflict(format!(
                "Cannot overwrite directory '{dest}' with file '{src}'"
            )));
        }
        let target = if is_dir(dest) {
            paths::join(dest, &paths::base_name(src))
        } else {
            dest.to_string()
        };
        return copy_file(src, &target);
    }
    if mapping.force() {
        match removals {
            Some(removals) => {
                for path in removals {
                    remove_file_and_prune(path, dest)?;
                }
            }
            None => cleanup_folder(mapping, dest)?,
        }
    }
    transfer_folder(mapping, src, dest)
}

/// Copies one file atomically, keeping the source's mode.
pub fn copy_file(src: &str, dest: &str) -> Result<()> {
    if is_dir(dest) {
        return Err(TransferError::TypeConflict(format!(
            "Cannot overwrite directory '{dest}' with file '{src}'"
        )));
    }
    fs::create_dir_all(paths::dir_name(dest)).map_err(|e| TransferError::from_io(&e))?;
    let tmp = format!("{dest}.tmp.{}", std::process::id());
    let copied = copy_preserving_mode(src, &tmp).and_then(|()| fs::rename(&tmp, dest));
    copied.map_err(|error| {
        let _ = fs::remove_file(&tmp);
        TransferError::from_io(&error)
    })
}

fn copy_preserving_mode(src: &str, tmp: &str) -> io::Result<()> {
    let mode = fs::metadata(src)?.permissions().mode() & 0o777;
    let mut input = File::open(src)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .open(tmp)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all().or(Ok(()))
}

fn transfer_folder(mapping: &Mapping, src: &str, dest: &str) -> Result<()> {
    fs::create_dir_all(dest).map_err(|e| TransferError::from_io(&e))?;
    let mut names: Vec<String> = fs::read_dir(src)
        .map_err(|e| TransferError::from_io(&e))?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let full = paths::join(src, &name);
        if !mapping.bidirectional_include(&full) || mapping.ignore(&full) {
            continue;
        }
        let target = paths::join(dest, &name);
        let kind = fs::symlink_metadata(&full)
            .map_err(|e| TransferError::from_io(&e))?
            .file_type();
        if kind.is_symlink() {
            copy_symlink(&full, &target)?;
        } else if kind.is_dir() {
            transfer_folder(mapping, &full, &target)?;
        } else if kind.is_file() {
            copy_file(&full, &target)?;
        }
    }
    Ok(())
}

/// Recreates the link `src` is at `dest`, pointing where `src` points.
pub fn copy_symlink(src: &str, dest: &str) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(dest)
        && meta.is_dir()
    {
        return Err(TransferError::TypeConflict(format!(
            "Cannot overwrite directory '{dest}' with symlink '{src}'"
        )));
    }
    fs::create_dir_all(paths::dir_name(dest)).map_err(|e| TransferError::from_io(&e))?;
    let target = fs::read_link(src).map_err(|e| TransferError::from_symlink_io(&e))?;
    if fs::symlink_metadata(dest).is_ok() {
        fs::remove_file(dest).map_err(|e| TransferError::from_symlink_io(&e))?;
    }
    std::os::unix::fs::symlink(target, dest).map_err(|e| TransferError::from_symlink_io(&e))
}

/// Deletes the file at `path`, then each folder above it that the deletion
/// left empty, stopping at `root`.
pub fn remove_file_and_prune(path: &str, root: &str) -> Result<()> {
    if !is_file(path) && !is_symlink(path) {
        return Ok(());
    }
    fs::remove_file(path).map_err(|e| TransferError::from_io(&e))?;
    let root = paths::clean(root);
    let mut dir = paths::dir_name(path);
    while dir != root && dir.starts_with(&root) {
        if !dir_is_empty(&dir).map_err(|e| TransferError::from_io(&e))? {
            break;
        }
        fs::remove_dir(&dir).map_err(|e| TransferError::from_io(&e))?;
        dir = paths::dir_name(&dir);
    }
    Ok(())
}

fn cleanup_folder(mapping: &Mapping, dest: &str) -> Result<()> {
    let target = paths::clean(dest);
    if !is_dir(&target) {
        return Ok(());
    }
    fsutil::walk(&target, &mut |path, directory| {
        if path == target {
            return Ok(Walk::Continue);
        }
        if mapping.ignore(path) || !mapping.include(path) {
            return Ok(if directory {
                Walk::SkipDir
            } else {
                Walk::Continue
            });
        }
        if directory {
            if dir_is_empty(path)? {
                fs::remove_dir(path)?;
                return Ok(Walk::SkipDir);
            }
            return Ok(Walk::Continue);
        }
        if is_file(path) {
            fs::remove_file(path)?;
        }
        Ok(Walk::Continue)
    })
    .map_err(|e| TransferError::from_io(&e))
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
        fn at(&self, rel: &str) -> String {
            format!("{}/{rel}", self.root)
        }
        fn write(&self, rel: &str, content: &str) {
            fs::create_dir_all(paths::dir_name(&self.at(rel))).unwrap();
            fs::write(self.at(rel), content).unwrap();
        }
        fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.at(rel)).unwrap()
        }
        fn mapping(&self, attrs: Attributes) -> Mapping {
            Mapping::new(
                Attributes {
                    src: self.at("src"),
                    dest: self.at("dest"),
                    ..attrs
                },
                &Env::fixed([("HOME", self.at("home"))]),
            )
        }
    }

    #[test]
    fn a_folder_is_copied_with_its_subfolders_and_dotfiles() {
        let tree = Tree::new();
        tree.write("src/a/.hidden", "h");
        tree.write("src/b", "b");
        run(&tree.mapping(Attributes::default()), Some(&[])).unwrap();
        assert_eq!(tree.read("dest/a/.hidden"), "h");
        assert_eq!(tree.read("dest/b"), "b");
    }

    #[test]
    fn a_copy_keeps_the_sources_mode_and_leaves_no_temporary_file() {
        let tree = Tree::new();
        tree.write("src/run.sh", "#!/bin/sh");
        fs::set_permissions(tree.at("src/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        run(&tree.mapping(Attributes::default()), Some(&[])).unwrap();
        let mode = fs::metadata(tree.at("dest/run.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o755);
        assert_eq!(fsutil::files_under(&tree.at("dest")), ["run.sh"]);
    }

    #[test]
    fn a_symlink_is_recreated_with_its_target_never_followed() {
        let tree = Tree::new();
        tree.write("src/real", "x");
        std::os::unix::fs::symlink("real", tree.at("src/link")).unwrap();
        run(&tree.mapping(Attributes::default()), Some(&[])).unwrap();
        assert_eq!(
            fs::read_link(tree.at("dest/link")).unwrap().to_str(),
            Some("real")
        );
    }

    #[test]
    fn a_file_never_replaces_a_folder() {
        let tree = Tree::new();
        tree.write("src/thing", "x");
        fs::create_dir_all(tree.at("dest/thing")).unwrap();
        let error = run(&tree.mapping(Attributes::default()), Some(&[])).unwrap_err();
        assert!(matches!(error, TransferError::TypeConflict(_)), "{error:?}");
        assert!(is_dir(&tree.at("dest/thing")));
    }

    #[test]
    fn only_and_ignore_decide_what_is_copied() {
        let tree = Tree::new();
        tree.write("src/keep/a", "a");
        tree.write("src/keep/skip/b", "b");
        tree.write("src/other/c", "c");
        let mapping = tree.mapping(Attributes {
            only: vec!["keep".to_string()],
            ignore: vec!["keep/skip".to_string()],
            ..Attributes::default()
        });
        run(&mapping, Some(&[])).unwrap();
        assert_eq!(fsutil::files_under(&tree.at("dest")), ["keep/a"]);
    }

    #[test]
    fn force_deletes_the_named_removals_and_the_folders_they_leave_empty() {
        let tree = Tree::new();
        tree.write("src/a", "a");
        tree.write("dest/old/deep/stale", "x");
        tree.write("dest/old/kept", "x");
        let mapping = tree.mapping(Attributes {
            force: true,
            ..Attributes::default()
        });
        run(&mapping, Some(&[tree.at("dest/old/deep/stale")])).unwrap();
        assert_eq!(fsutil::files_under(&tree.at("dest")), ["a", "old/kept"]);
        assert!(!fsutil::exists(&tree.at("dest/old/deep")));
    }

    #[test]
    fn force_with_no_named_removals_scans_the_destination_for_what_the_filters_cover() {
        let tree = Tree::new();
        tree.write("src/a", "a");
        tree.write("dest/stale", "x");
        tree.write("dest/secret/key", "x");
        let mapping = tree.mapping(Attributes {
            force: true,
            ignore: vec!["secret".to_string()],
            ..Attributes::default()
        });
        run(&mapping, None).unwrap();
        assert_eq!(fsutil::files_under(&tree.at("dest")), ["a", "secret/key"]);
    }

    #[test]
    fn a_file_mapping_writes_its_one_file() {
        let tree = Tree::new();
        tree.write("src/f", "new");
        tree.write("dest/f", "old");
        let mapping = Mapping::new(
            Attributes {
                src: tree.at("src/f"),
                dest: tree.at("dest/f"),
                ..Attributes::default()
            },
            &Env::fixed([("HOME", tree.at("home"))]),
        );
        run(&mapping, Some(&[])).unwrap();
        assert_eq!(tree.read("dest/f"), "new");
    }
}
