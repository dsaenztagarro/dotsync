//! A configuration can be a payload of the run it governs: a mapping that
//! sweeps up one of the files the configuration was read from. That is legal,
//! since a folder mapping may simply contain it, so it is reported and never
//! refused; which side the file sits on decides what the report warns of.

use crate::mapping::Mapping;
use crate::paths;

use super::Provenance;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// On the destination side: the run rewrites the configuration it was
    /// planned from, so an incoming rule governs the next run, not this one.
    Overwritten,
    /// On the source side: the run copies the live configuration over the far
    /// copy, so an edit made there is reverted without showing as a change.
    CopiedOut,
}

#[derive(Debug, Clone)]
pub struct SelfReference {
    pub config_file: String,
    pub mapping: Mapping,
    pub role: Role,
}

pub fn self_references(mappings: &[Mapping], provenance: &Provenance) -> Vec<SelfReference> {
    let mut found = Vec::new();
    for file in provenance.files() {
        for mapping in mappings.iter().filter(|mapping| mapping.valid()) {
            let path = paths::sanitize_path(&file, mapping.env());
            let role = if transfers(mapping, mapping.dest(), &path) {
                Role::Overwritten
            } else if transfers(mapping, mapping.src(), &path) {
                Role::CopiedOut
            } else {
                continue;
            };
            found.push(SelfReference {
                config_file: file.clone(),
                mapping: mapping.clone(),
                role,
            });
        }
    }
    found
}

fn transfers(mapping: &Mapping, side: &str, path: &str) -> bool {
    paths::is_parent_or_same(side, path) && !mapping.skip(path)
}
