//! Filesystem predicates that follow symlinks, the size-first comparison, and
//! the walk the diff engine and the transfer share.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub fn exists(path: &str) -> bool {
    fs::metadata(path).is_ok()
}

pub fn is_file(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

pub fn is_dir(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_dir())
}

pub fn is_symlink(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// A path that could not be read, and why: the system's own error names no
/// path.
#[derive(Debug)]
pub struct Unreadable {
    pub path: String,
    cause: io::Error,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.cause)
    }
}

impl std::error::Error for Unreadable {}

fn at(path: &str) -> impl Fn(io::Error) -> io::Error + '_ {
    move |cause| {
        let path = path.to_string();
        io::Error::new(cause.kind(), Unreadable { path, cause })
    }
}

/// Whether two regular files differ: one stat each, and bytes only when the
/// sizes agree.
pub fn files_differ(a: &str, b: &str) -> io::Result<bool> {
    if fs::metadata(a).map_err(at(a))?.len() != fs::metadata(b).map_err(at(b))?.len() {
        return Ok(true);
    }
    let (mut fa, mut fb) = (File::open(a).map_err(at(a))?, File::open(b).map_err(at(b))?);
    let (mut buf_a, mut buf_b) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let read_a = read_full(&mut fa, &mut buf_a)?;
        let read_b = read_full(&mut fb, &mut buf_b)?;
        if read_a != read_b || buf_a[..read_a] != buf_b[..read_b] {
            return Ok(true);
        }
        if read_a == 0 {
            return Ok(false);
        }
    }
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

pub fn dir_is_empty(path: &str) -> io::Result<bool> {
    Ok(fs::read_dir(path)?.next().is_none())
}

/// What a walk does after visiting an entry.
pub enum Walk {
    Continue,
    /// Do not descend into this directory.
    SkipDir,
}

/// Visits `root` and everything under it in lexical order, parents first. A
/// `root` that is a link is followed, since it names the tree to read; a link
/// found beneath it is never followed. `visit` gets the path and whether the
/// entry is a directory. A pipe, a socket or a device is not visited: nothing
/// can copy one, and reading a pipe blocks for ever.
pub fn walk(root: &str, visit: &mut dyn FnMut(&str, bool) -> io::Result<Walk>) -> io::Result<()> {
    let kind = fs::metadata(root)
        .or_else(|_| fs::symlink_metadata(root))?
        .file_type();
    visit_tree(root, kind, visit)
}

fn special(kind: fs::FileType) -> bool {
    !(kind.is_dir() || kind.is_file() || kind.is_symlink())
}

/// Whether `path` is a pipe, a socket or a device, which `walk` passes over.
pub fn is_special(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| special(meta.file_type()))
}

fn visit_tree(
    path: &str,
    kind: fs::FileType,
    visit: &mut dyn FnMut(&str, bool) -> io::Result<Walk>,
) -> io::Result<()> {
    if special(kind) {
        return Ok(());
    }
    let is_directory = kind.is_dir();
    if let Walk::SkipDir = visit(path, is_directory)? {
        return Ok(());
    }
    if !is_directory {
        return Ok(());
    }
    let mut names: Vec<String> = fs::read_dir(path)
        .map_err(at(path))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let child = format!("{}/{name}", path.trim_end_matches('/'));
        let kind = fs::symlink_metadata(&child)
            .map_err(at(&child))?
            .file_type();
        visit_tree(&child, kind, visit)?;
    }
    Ok(())
}

/// Every regular file under `root`, relative to it.
pub fn files_under(root: &str) -> Vec<String> {
    let mut files = Vec::new();
    let _ = walk(root, &mut |path, is_directory| {
        if !is_directory && path != root {
            files.push(path[root.len()..].trim_start_matches('/').to_string());
        }
        Ok(Walk::Continue)
    });
    files
}

pub fn modified(path: &str) -> Option<std::time::SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

pub fn read_lossy(path: &Path) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_different_sizes_differ_without_reading_them() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&a, "one").unwrap();
        fs::write(&b, "three").unwrap();
        assert!(files_differ(a.to_str().unwrap(), b.to_str().unwrap()).unwrap());
    }

    #[test]
    fn files_of_one_size_differ_only_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            dir.path().join("a"),
            dir.path().join("b"),
            dir.path().join("c"),
        );
        fs::write(&a, "same").unwrap();
        fs::write(&b, "same").unwrap();
        fs::write(&c, "sane").unwrap();
        assert!(!files_differ(a.to_str().unwrap(), b.to_str().unwrap()).unwrap());
        assert!(files_differ(a.to_str().unwrap(), c.to_str().unwrap()).unwrap());
    }

    #[test]
    fn a_walk_visits_parents_first_in_lexical_order_and_can_skip_a_subtree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap().to_string();
        fs::create_dir_all(dir.path().join("b/skip")).unwrap();
        fs::write(dir.path().join("b/skip/x"), "").unwrap();
        fs::write(dir.path().join("b/y"), "").unwrap();
        fs::write(dir.path().join("a"), "").unwrap();

        let mut seen = Vec::new();
        walk(&root, &mut |path, is_directory| {
            seen.push(path[root.len()..].to_string());
            Ok(if is_directory && path.ends_with("skip") {
                Walk::SkipDir
            } else {
                Walk::Continue
            })
        })
        .unwrap();

        assert_eq!(seen, ["", "/a", "/b", "/b/skip", "/b/y"]);
        assert_eq!(files_under(&root), ["a", "b/skip/x", "b/y"]);
    }
}
