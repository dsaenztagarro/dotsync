//! What a pull placed for an `only` mapping, so a file the filter no longer
//! matches can be removed on a later pull without `force`.

use std::collections::HashSet;
use std::fs;

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Serialize, Deserialize, Default)]
struct Document {
    files: Vec<String>,
}

pub struct Manifest {
    dest: String,
    path: String,
}

impl Manifest {
    pub fn new(dest: &str, key: &str, manifests_root: &str) -> Manifest {
        Manifest {
            dest: dest.to_string(),
            path: paths::join(manifests_root, &format!("{key}.json")),
        }
    }

    pub fn read(&self) -> Vec<String> {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str::<Document>(&text).ok())
            .map(|document| document.files)
            .unwrap_or_default()
    }

    pub fn write(&self, files: &[String]) -> std::io::Result<()> {
        let mut files = files.to_vec();
        files.sort();
        fs::create_dir_all(paths::dir_name(&self.path))?;
        let text = serde_json::to_string_pretty(&Document { files })?;
        fs::write(&self.path, text)
    }

    /// The recorded files `current` no longer holds, as destination paths.
    pub fn orphans(&self, current: &[String]) -> Vec<String> {
        let current: HashSet<&String> = current.iter().collect();
        self.read()
            .iter()
            .filter(|file| !current.contains(file))
            .map(|file| paths::join(&self.dest, file))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_file_the_current_set_lacks_is_an_orphan_at_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let manifest = Manifest::new("/dest", "xdg_config--nvim/lua", root);
        assert!(manifest.orphans(&[]).is_empty());

        manifest.write(&["b".to_string(), "a".to_string()]).unwrap();

        assert_eq!(manifest.read(), ["a", "b"]);
        assert_eq!(manifest.orphans(&["a".to_string()]), ["/dest/b"]);
    }
}
