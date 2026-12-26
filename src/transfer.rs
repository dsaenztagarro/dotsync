//! The write side of a sync. A file is copied to a temporary name beside its
//! destination and renamed over it, so an interrupted run never leaves half a
//! file; symlinks are recreated, never followed; a directory is never
//! replaced by a file or the reverse.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use crate::error::TransferError;
use crate::fsutil::{dir_is_empty, is_dir, is_file, is_symlink};
use crate::paths;

type Result<T> = std::result::Result<T, TransferError>;

/// Copies what is at `src`, a link as a link.
pub fn copy(src: &str, dest: &str) -> Result<()> {
    if is_symlink(src) {
        copy_symlink(src, dest)
    } else {
        copy_file(src, dest)
    }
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

/// Recreates the link `src` is at `dest`, pointing where `src` points.
fn copy_symlink(src: &str, dest: &str) -> Result<()> {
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
/// left empty, stopping at `root` or at a folder `other`, the far side, has.
pub fn remove_file_and_prune(path: &str, root: &str, other: &str) -> Result<()> {
    if !is_file(path) && !is_symlink(path) {
        return Ok(());
    }
    fs::remove_file(path).map_err(|e| TransferError::from_io(&e))?;
    let root = paths::clean(root);
    let mut dir = paths::dir_name(path);
    while dir != root && dir.starts_with(&root) {
        let kept = is_dir(&paths::join(other, &dir[root.len()..]));
        if kept || !dir_is_empty(&dir).map_err(|e| TransferError::from_io(&e))? {
            break;
        }
        fs::remove_dir(&dir).map_err(|e| TransferError::from_io(&e))?;
        dir = paths::dir_name(&dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil::{exists, files_under};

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
    }

    #[test]
    fn a_copy_keeps_the_sources_mode_makes_the_folders_it_needs_and_leaves_no_temporary_file() {
        let tree = Tree::new();
        tree.write("src/run.sh", "#!/bin/sh");
        fs::set_permissions(tree.at("src/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        copy_file(&tree.at("src/run.sh"), &tree.at("dest/new/run.sh")).unwrap();
        let meta = fs::metadata(tree.at("dest/new/run.sh")).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);
        assert_eq!(files_under(&tree.at("dest")), ["new/run.sh"]);
    }

    #[test]
    fn a_symlink_is_recreated_with_its_target_never_followed() {
        let tree = Tree::new();
        std::os::unix::fs::symlink("real", tree.at("src/link")).unwrap();
        tree.write("dest/link", "a file in its place");
        copy_symlink(&tree.at("src/link"), &tree.at("dest/link")).unwrap();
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
        let error = copy_file(&tree.at("src/thing"), &tree.at("dest/thing")).unwrap_err();
        assert!(matches!(error, TransferError::TypeConflict(_)), "{error:?}");
        assert!(is_dir(&tree.at("dest/thing")));
    }

    #[test]
    fn a_removal_deletes_the_folders_it_leaves_empty_and_stops_at_the_first_that_is_not() {
        let tree = Tree::new();
        tree.write("dest/old/deep/stale", "x");
        tree.write("dest/old/kept", "x");
        remove_file_and_prune(
            &tree.at("dest/old/deep/stale"),
            &tree.at("dest"),
            &tree.at("src"),
        )
        .unwrap();
        assert!(!exists(&tree.at("dest/old/deep")));
        assert_eq!(files_under(&tree.at("dest")), ["old/kept"]);
    }
}
