use std::borrow::Cow;
use std::path::Path;

use super::ancestry::demote;
use super::folder_match::{fingerprint_of, read_state_bytes, CheckpointFingerprint};
use super::legacy_import::read_legacy;
use super::save::install_checkpoint;
use super::{parse_disk_state, Loaded};

enum LegacyMap {
    Import,
    Ignore,
}

pub(crate) fn load(root: &Path, collection_id: &str) -> Loaded {
    load_folder_checkpoint(root, collection_id, LegacyMap::Import)
}

/// For a folder swapped in mid-session: it is not one being upgraded, so a
/// pre-port `.app-state.json` in it is a stale map, not a restart point.
pub(crate) fn reload(root: &Path, collection_id: &str) -> Loaded {
    load_folder_checkpoint(root, collection_id, LegacyMap::Ignore)
}

fn load_folder_checkpoint(root: &Path, collection_id: &str, legacy: LegacyMap) -> Loaded {
    let read = read_state_bytes(root);
    let mut checkpoint = fingerprint_of(read.as_ref().ok().and_then(Option::as_deref));
    let parsed = match &read {
        Ok(Some(bytes)) => parse_disk_state(bytes),
        Ok(None) => match legacy {
            LegacyMap::Import => read_legacy(root),
            LegacyMap::Ignore => None,
        },
        Err(_) => None,
    };
    let Some(mut disk) = parsed else {
        return Loaded {
            checkpoint,
            ..Loaded::default()
        };
    };
    let has_data = disk.max_version != 0
        || !disk.object_map.is_empty()
        || !disk.pending_creates.is_empty()
        || !disk.folders.is_empty();
    if has_data && disk.collection_id.as_deref() != Some(collection_id) {
        let _ = demote(root);
        return Loaded {
            checkpoint: fingerprint_of(read_state_bytes(root).ok().flatten().as_deref()),
            ..Loaded::default()
        };
    }
    // A legacy map has no checkpoint to fingerprint, so an emptied folder would
    // read as local deletes. One that cannot be written as a checkpoint is
    // dropped: the bootstrap pull then hash-dedups against local files.
    if matches!(read, Ok(None)) {
        disk.collection_id = Some(Cow::Owned(collection_id.to_owned()));
        if let Ok(json) = serde_json::to_string_pretty(&disk) {
            let _ = install_checkpoint(root, &json, &mut checkpoint);
        }
        if checkpoint == CheckpointFingerprint::Absent {
            return Loaded::default();
        }
    }
    Loaded {
        object_map: disk.object_map.into_owned(),
        pending_creates: disk.pending_creates.into_owned(),
        max_version: disk.max_version,
        pull_cursor: disk.pull_cursor.unwrap_or(0),
        checkpoint,
        folders: disk.folders,
    }
}
