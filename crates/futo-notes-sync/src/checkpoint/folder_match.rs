use std::path::Path;

use futo_notes_core::hash::hash_sha256_bytes;

use super::save::checkpoint_json;
use super::{state_path, ConnectedState};
use crate::sync::SyncErrorKind;

/// What `.e2ee-state.json` held when a state last loaded or saved it. The
/// object map is only true of a folder whose checkpoint still holds this: a
/// folder deleted and recreated, or restored from a backup, holds something
/// else, and its missing notes are not local deletes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum CheckpointFingerprint {
    #[default]
    Absent,
    Sha256(String),
}

pub(crate) const VAULT_CHANGED_DURING_SYNC: &str =
    "Your notes folder changed while syncing. Sync again.";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FolderCheckpoint {
    Unchanged,
    Changed,
    /// The folder is gone or its checkpoint cannot be read: no answer.
    Unreadable(String),
}

/// A missing folder is an error, never `None`: a vanished vault is not an
/// empty one.
pub(super) fn read_state_bytes(root: &Path) -> Result<Option<Vec<u8>>, String> {
    if !root.is_dir() {
        return Err(format!("Vault folder is missing: {}", root.display()));
    }
    match std::fs::read(state_path(root)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot read the sync checkpoint: {error}")),
    }
}

pub(super) fn fingerprint_of(bytes: Option<&[u8]>) -> CheckpointFingerprint {
    bytes.map_or(CheckpointFingerprint::Absent, |bytes| {
        CheckpointFingerprint::Sha256(hash_sha256_bytes(bytes))
    })
}

pub(crate) fn require_folder_checkpoint(
    root: &Path,
    state: &ConnectedState,
) -> Result<(), SyncErrorKind> {
    match compare_with_folder(root, state) {
        FolderCheckpoint::Unchanged => Ok(()),
        FolderCheckpoint::Changed => Err(SyncErrorKind::Io(VAULT_CHANGED_DURING_SYNC.to_owned())),
        FolderCheckpoint::Unreadable(error) => Err(vault_folder_error(root, error)),
    }
}

pub(crate) fn compare_with_folder(root: &Path, state: &ConnectedState) -> FolderCheckpoint {
    match read_state_bytes(root) {
        Ok(bytes) if fingerprint_of(bytes.as_deref()) == state.checkpoint => {
            FolderCheckpoint::Unchanged
        }
        Ok(_) => FolderCheckpoint::Changed,
        Err(error) => FolderCheckpoint::Unreadable(error),
    }
}

pub(crate) fn vault_folder_error(root: &Path, error: String) -> SyncErrorKind {
    if root.is_dir() {
        return SyncErrorKind::Io(error);
    }
    SyncErrorKind::VaultMissing(root.display().to_string())
}

/// Whether the checkpoint this state last loaded or wrote holds exactly it:
/// false once a save of newer progress failed.
pub(crate) fn is_saved(state: &ConnectedState) -> bool {
    checkpoint_json(state)
        .is_ok_and(|json| fingerprint_of(Some(json.as_bytes())) == state.checkpoint)
}
