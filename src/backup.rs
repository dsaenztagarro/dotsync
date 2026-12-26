//! What a pull keeps of the files it replaces: a folder per run, holding each
//! file and link the run overwrote or removed as the run found it.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;

use crate::config::Config;
use crate::error::TransferError;
use crate::fsutil::{is_file, is_symlink};
use crate::{paths, transfer};

/// How many backups are kept.
const KEPT: usize = 10;

/// The backup one run takes.
pub struct Backup {
    /// The folder every run's backup goes in.
    all: String,
    root: String,
    /// The entries the run itself put in place, by inode: however a later row
    /// spells one, it is not something the run found.
    placed: HashSet<(u64, u64)>,
    holds_any: bool,
}

impl Backup {
    /// A backup named by the time, `YYYYMMDDHHMMSS`, and by a number too when
    /// an earlier run of the same second has that name.
    pub fn new(config: &Config) -> Backup {
        let all = config.backups_root();
        let named = paths::join(
            &all,
            &jiff::Zoned::now().strftime("%Y%m%d%H%M%S").to_string(),
        );
        let root = std::iter::once(named.clone())
            .chain((2..).map(|n| format!("{named}-{n:03}")))
            .find(|root| fs::symlink_metadata(root).is_err())
            .unwrap_or(named);
        Backup {
            all,
            root,
            placed: HashSet::new(),
            holds_any: false,
        }
    }

    /// Copies the file or link at `path` in, a link as a link; nothing there,
    /// or something this run put there, is nothing to keep. It goes to its
    /// real path, the folders above it spelled without links, so no path in a
    /// backup runs through a link the backup holds.
    pub fn save(&mut self, path: &str) -> Result<(), TransferError> {
        let ours = identity(path).is_some_and(|entry| self.placed.contains(&entry));
        if ours || !(is_file(path) || is_symlink(path)) {
            return Ok(());
        }
        let failed = |reason: String| {
            TransferError::Other(format!(
                "Left as it was, the backup of '{path}' failed: {reason}"
            ))
        };
        let folder =
            fs::canonicalize(paths::dir_name(path)).map_err(|error| failed(error.to_string()))?;
        let real = paths::join(&folder.to_string_lossy(), &paths::base_name(path));
        transfer::copy(path, &paths::join(&self.root, &real))
            .map_err(|error| failed(error.message().to_string()))?;
        self.holds_any = true;
        Ok(())
    }

    /// Notes that the run put what is at `path` there.
    pub fn placed(&mut self, path: &str) {
        self.placed.extend(identity(path));
    }

    /// The backup's folder and the older ones deleted to make room for it;
    /// `None` when the run replaced nothing.
    pub fn finish(self) -> Option<(String, Vec<String>)> {
        self.holds_any
            .then(|| (self.root, delete_oldest(&self.all)))
    }
}

/// Which entry is at `path`, a link being itself and not what it leads to.
fn identity(path: &str) -> Option<(u64, u64)> {
    let entry = fs::symlink_metadata(path).ok()?;
    Some((entry.dev(), entry.ino()))
}

/// Deletes every backup in `all` past the newest [`KEPT`], returning them.
fn delete_oldest(all: &str) -> Vec<String> {
    let mut backups: Vec<String> = fs::read_dir(all)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| paths::join(all, &entry.file_name().to_string_lossy()))
        .collect();
    backups.sort_by(|a, b| b.cmp(a));
    let oldest: Vec<String> = backups.into_iter().skip(KEPT).collect();
    for backup in &oldest {
        let _ = fs::remove_dir_all(backup);
    }
    oldest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ten_newest_backups_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let all = dir.path().to_str().unwrap();
        for n in 0..12 {
            fs::create_dir_all(format!("{all}/202601010000{n:02}")).unwrap();
        }
        let deleted = delete_oldest(all);
        assert_eq!(deleted.len(), 2);
        assert!(deleted[0].ends_with("20260101000001"));
        assert!(!is_file(&deleted[1]) && fs::metadata(&deleted[1]).is_err());
    }
}
