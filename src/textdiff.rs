//! The content difference of one file, as lines a surface can paint: what the
//! destination holds now against what the source would make it.

use std::fs;

use similar::{ChangeTag, TextDiff};

use crate::fsutil::{is_dir, is_symlink};

/// Above this a file is described, not diffed: a diff nobody would read.
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A hunk header, `@@ -1,3 +1,4 @@`.
    Hunk(String),
    Context(String),
    Added(String),
    Removed(String),
    /// A sentence standing in for a diff that cannot be drawn.
    Note(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub lines: Vec<Line>,
    pub added: usize,
    pub removed: usize,
}

impl FileDiff {
    fn note(text: impl Into<String>) -> FileDiff {
        FileDiff {
            lines: vec![Line::Note(text.into())],
            ..FileDiff::default()
        }
    }

    /// The diff as `diff -u` writes it, under the two names given.
    pub fn unified(&self, old_name: &str, new_name: &str) -> String {
        let mut out = format!("--- {old_name}\n+++ {new_name}\n");
        for line in &self.lines {
            match line {
                Line::Hunk(text) => out.push_str(&format!("{text}\n")),
                Line::Context(text) => out.push_str(&format!(" {text}\n")),
                Line::Added(text) => out.push_str(&format!("+{text}\n")),
                Line::Removed(text) => out.push_str(&format!("-{text}\n")),
                Line::Note(text) => out.push_str(&format!("# {text}\n")),
            }
        }
        out
    }
}

enum Side {
    Absent,
    Text(String),
    Described(String),
}

fn read(path: Option<&str>) -> Side {
    let Some(path) = path else {
        return Side::Absent;
    };
    if is_symlink(path) {
        let target = fs::read_link(path)
            .map(|target| target.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Side::Described(format!("symlink to {target}"));
    }
    if is_dir(path) {
        return Side::Described("a folder".to_string());
    }
    let Ok(meta) = fs::metadata(path) else {
        return Side::Absent;
    };
    if !meta.is_file() {
        return Side::Described("not a regular file".to_string());
    }
    if meta.len() > MAX_BYTES {
        return Side::Described(format!("{} bytes, too large to show", meta.len()));
    }
    match fs::read(path) {
        Ok(bytes) if bytes.iter().take(8000).any(|byte| *byte == 0) => {
            Side::Described(format!("binary, {} bytes", bytes.len()))
        }
        Ok(bytes) => Side::Text(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) => Side::Described(format!("unreadable: {error}")),
    }
}

/// What turning the file at `old` into the file at `new` changes, with
/// `context` unchanged lines around each change. A side that does not exist
/// is `None`.
pub fn file_diff(old: Option<&str>, new: Option<&str>, context: usize) -> FileDiff {
    let (old_text, new_text) = match (read(old), read(new)) {
        (Side::Absent, Side::Absent) => return FileDiff::note("neither side exists any more"),
        (Side::Described(old), Side::Described(new)) => {
            return FileDiff::note(format!("{old}, replaced by {new}"));
        }
        (Side::Described(old), Side::Absent) => return FileDiff::note(format!("{old}, removed")),
        (Side::Absent, Side::Described(new)) => return FileDiff::note(format!("{new}, added")),
        (Side::Described(old), Side::Text(_)) => {
            return FileDiff::note(format!("{old}, replaced by a text file"));
        }
        (Side::Text(_), Side::Described(new)) => {
            return FileDiff::note(format!("a text file, replaced by {new}"));
        }
        (Side::Absent, Side::Text(new)) => (String::new(), new),
        (Side::Text(old), Side::Absent) => (old, String::new()),
        (Side::Text(old), Side::Text(new)) => (old, new),
    };

    let diff = TextDiff::from_lines(&old_text, &new_text);
    let mut out = FileDiff::default();
    for hunk in diff.unified_diff().context_radius(context).iter_hunks() {
        out.lines.push(Line::Hunk(hunk.header().to_string()));
        for change in hunk.iter_changes() {
            let text = change.value().trim_end_matches(['\n', '\r']).to_string();
            out.lines.push(match change.tag() {
                ChangeTag::Equal => Line::Context(text),
                ChangeTag::Insert => {
                    out.added += 1;
                    Line::Added(text)
                }
                ChangeTag::Delete => {
                    out.removed += 1;
                    Line::Removed(text)
                }
            });
        }
    }
    if out.lines.is_empty() {
        return FileDiff::note("the two files are identical");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dir: &tempfile::TempDir, name: &str, content: &[u8]) -> String {
        let path = dir.path().join(name);
        fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn a_changed_line_is_removed_and_added_between_its_context() {
        let dir = tempfile::tempdir().unwrap();
        let old = file(&dir, "old", b"a\nb\nc\n");
        let new = file(&dir, "new", b"a\nB\nc\n");
        let diff = file_diff(Some(&old), Some(&new), 3);
        assert_eq!(
            diff.lines,
            [
                Line::Hunk("@@ -1,3 +1,3 @@".to_string()),
                Line::Context("a".to_string()),
                Line::Removed("b".to_string()),
                Line::Added("B".to_string()),
                Line::Context("c".to_string()),
            ]
        );
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert!(
            diff.unified("a/f", "b/f")
                .starts_with("--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n")
        );
    }

    #[test]
    fn a_file_with_no_counterpart_is_all_added_or_all_removed() {
        let dir = tempfile::tempdir().unwrap();
        let only = file(&dir, "only", b"x\ny\n");
        assert_eq!(file_diff(None, Some(&only), 3).added, 2);
        assert_eq!(file_diff(Some(&only), None, 3).removed, 2);
    }

    #[test]
    fn a_binary_file_is_described_never_diffed() {
        let dir = tempfile::tempdir().unwrap();
        let old = file(&dir, "old", b"\x00\x01\x02");
        let new = file(&dir, "new", b"\x00\x01\x02\x03");
        assert_eq!(
            file_diff(Some(&old), Some(&new), 3).lines,
            [Line::Note(
                "binary, 3 bytes, replaced by binary, 4 bytes".to_string()
            )]
        );
    }

    #[test]
    fn a_symlink_is_described_by_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink("target", &link).unwrap();
        assert_eq!(
            file_diff(None, link.to_str(), 3).lines,
            [Line::Note("symlink to target, added".to_string())]
        );
    }
}
