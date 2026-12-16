use std::borrow::Cow;
use std::path::Path;

use futo_notes_core::files::vault_fs::{self, WriteError};

use super::folder_match::{fingerprint_of, read_state_bytes, CheckpointFingerprint};
use super::unsynced_roots::{is_unsynced, set_unsynced};
use super::{state_path, ConnectedState, DiskState, STATE_FILE};

pub(super) fn checkpoint_json(state: &ConnectedState) -> Result<String, String> {
    let disk = DiskState {
        version: 1,
        object_map: Cow::Borrowed(&state.object_map),
        pending_creates: Cow::Borrowed(&state.pending_creates),
        max_version: state.max_version,
        pull_cursor: Some(state.pull_cursor),
        collection_id: Some(Cow::Borrowed(&state.collection_id)),
        folders: state.folders.clone(),
    };
    serde_json::to_string_pretty(&disk).map_err(|e| e.to_string())
}

pub(super) fn install_checkpoint(
    root: &Path,
    json: &str,
    checkpoint: &mut CheckpointFingerprint,
) -> Result<(), String> {
    let written =
        vault_fs::write_atomic_local_in_existing_parent(root, STATE_FILE, json.as_bytes());
    set_unsynced(root, written.is_err());
    if !matches!(written, Err(WriteError::Failed(_))) {
        *checkpoint = fingerprint_of(Some(json.as_bytes()));
    }
    written.map_err(String::from)
}

/// Writes the state's checkpoint, but only over the file this state last loaded
/// or saved, and only into a folder that still exists: anything else is
/// another vault's restart point, and overwriting it with this map would make
/// even a relaunch delete that vault's missing notes.
pub(crate) fn save(root: &Path, state: &mut ConnectedState) -> Result<(), String> {
    let json = checkpoint_json(state)?;
    let path = state_path(root);
    let current = read_state_bytes(root)?;
    if fingerprint_of(current.as_deref()) != state.checkpoint {
        return Err(format!(
            "Sync checkpoint changed outside this session: {}",
            path.display()
        ));
    }
    // Every cycle ends with a save, and a push and a pull each save once, so a
    // no-op cycle (the ~95% case: safety poll, echo of a remote change already
    // applied) rewrote this ~1 MB file twice — serialize, temp file, fsync,
    // rename, directory fsync — to land bytes identical to the ones already
    // there. Comparing against the file on disk (not against the previous
    // in-memory state) keeps every durability property: a missing, stale, or
    // torn file never matches and is rewritten as before.
    if current.as_deref() == Some(json.as_bytes()) {
        // Identical bytes normally mean a clean earlier write, already durable.
        // After one that failed (its directory fsync, say) they were installed
        // but never synced, and acknowledging them takes the fsync they missed.
        if is_unsynced(root) {
            vault_fs::sync_parent_local(root, STATE_FILE)?;
            set_unsynced(root, false);
        }
        return Ok(());
    }
    install_checkpoint(root, &json, &mut state.checkpoint)
}
