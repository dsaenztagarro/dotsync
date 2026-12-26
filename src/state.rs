//! What each file held when dotsync last synced it. With that base, two
//! copies that differ can be told apart: only the machine's changed, only the
//! mirror's changed, or both did. Without it the two can only be called
//! different.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::fsutil::is_file;
use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Synced {
    /// The SHA-256 of the content both sides held.
    pub hash: String,
    /// The mirror-side path it was synced with.
    pub remote: String,
    /// When, in seconds since the epoch.
    pub at: u64,
}

/// The record, keyed by the machine-side path.
#[derive(Debug, Default)]
pub struct SyncState {
    path: String,
    entries: BTreeMap<String, Synced>,
    dirty: bool,
}

impl SyncState {
    /// A record that cannot be read is an empty one: it is a hint, and losing
    /// it only makes a difference read as unclassified.
    pub fn load(path: &str) -> SyncState {
        let entries = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        SyncState {
            path: path.to_string(),
            entries,
            dirty: false,
        }
    }

    pub fn base(&self, local: &str) -> Option<&Synced> {
        self.entries.get(local)
    }

    pub fn record(&mut self, local: &str, remote: &str, hash: String) {
        let at = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        self.entries.insert(
            local.to_string(),
            Synced {
                hash,
                remote: remote.to_string(),
                at,
            },
        );
        self.dirty = true;
    }

    pub fn forget(&mut self, local: &str) {
        self.dirty |= self.entries.remove(local).is_some();
    }

    pub fn save(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        fs::create_dir_all(paths::dir_name(&self.path))?;
        let tmp = format!("{}.tmp.{}", self.path, std::process::id());
        fs::write(&tmp, serde_json::to_string_pretty(&self.entries)?)?;
        fs::rename(&tmp, &self.path)?;
        self.dirty = false;
        Ok(())
    }
}

/// The SHA-256 of a regular file's content. Anything else is refused unopened:
/// a link can lead to a pipe, and reading one blocks for ever.
pub fn hash_file(path: &str) -> io::Result<String> {
    if !is_file(path) {
        return Err(io::Error::other("not a regular file"));
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            read => hasher.update(&buffer[..read]),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_base_survives_a_save_and_a_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/synced.json");
        let path = path.to_str().unwrap();

        let mut state = SyncState::load(path);
        assert!(state.base("/l/f").is_none());
        state.record("/l/f", "/r/f", "abc".to_string());
        state.save().unwrap();

        let loaded = SyncState::load(path);
        assert_eq!(loaded.base("/l/f").map(|b| b.hash.as_str()), Some("abc"));
        assert_eq!(loaded.base("/l/f").map(|b| b.remote.as_str()), Some("/r/f"));
    }

    #[test]
    fn a_record_that_cannot_be_read_is_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("synced.json");
        fs::write(&path, "not json").unwrap();
        assert!(SyncState::load(path.to_str().unwrap()).base("/x").is_none());
    }

    #[test]
    fn the_hash_is_the_one_shasum_prints() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        fs::write(&path, "hello\n").unwrap();
        assert_eq!(
            hash_file(path.to_str().unwrap()).unwrap(),
            "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03"
        );
    }
}
