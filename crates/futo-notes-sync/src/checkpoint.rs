use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::server::StorageBroker;

use futo_notes_core::files::app_files::SYNC_STATE_FILE as STATE_FILE;
use serde::{Deserialize, Serialize, Serializer};

mod ancestry;
mod folder_match;
mod legacy_import;
mod load;
mod save;
mod unsynced_roots;

pub use ancestry::demote;
pub(crate) use ancestry::{clear_ancestry, load_ancestry, load_folder_ancestry, Ancestry};
pub(crate) use folder_match::{
    compare_with_folder, is_saved, require_folder_checkpoint, vault_folder_error,
    CheckpointFingerprint, FolderCheckpoint, VAULT_CHANGED_DURING_SYNC,
};
pub(crate) use load::{load, reload};
pub(crate) use save::save;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectState {
    pub object_id: String,
    pub version: u64,
    pub blob_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingCreate {
    #[serde(alias = "objectId")]
    pub mutation_id: String,
    pub original_name: String,
    pub hash: String,
    pub size_bytes: u64,
}

/// What this device knows about the server's folder records: one encrypted
/// object per folder, so an empty folder, and a folder's deletion, reach every
/// device (`sync/folders.rs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderState {
    /// False until this vault has read every folder record on the server once.
    /// Until then a folder missing here is never read as a local delete.
    #[serde(default)]
    pub adopted: bool,
    /// Folder path → its live records (object id → version). Usually one;
    /// two devices that record the same folder before seeing each other's
    /// record leave two, and the folder lives while any of them does.
    #[serde(default)]
    pub records: BTreeMap<String, BTreeMap<String, u64>>,
    /// Folder path → mutation id of a record create that has not been
    /// confirmed, so a retried create replays instead of duplicating.
    #[serde(default)]
    pub pending: BTreeMap<String, String>,
    /// Object id → the folder a record names, for each record filed under a
    /// different spelling in `records`: the directory this disk already holds
    /// for it (a case-insensitive or normalization-insensitive filesystem).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spellings: BTreeMap<String, String>,
}

impl FolderState {
    /// A vault that has already adopted the server's folder records — what
    /// every test not about adoption itself starts from.
    #[cfg(test)]
    pub(crate) fn adopted_for_tests() -> Self {
        Self {
            adopted: true,
            ..Self::default()
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.records.is_empty() && self.pending.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct ConnectedState {
    pub base_url: String,
    pub token: String,
    pub user_id: String,
    pub collection_id: String,
    pub vault_key: [u8; 32],
    pub object_map: HashMap<String, ObjectState>,
    pub(crate) pending_creates: HashMap<String, PendingCreate>,
    pub max_version: u64,
    pub pull_cursor: u64,
    pub oversize_skip: HashMap<String, i64>,
    /// Hosted only: where this vault's blobs live, and the broker that keeps
    /// its storage token. `None` is a server that serves blobs itself
    /// (`/blob-objects`), which is every self-hosted one. Never persisted —
    /// the checkpoint holds no credential.
    pub(crate) storage: Option<Arc<StorageBroker>>,
    /// Never persisted.
    pub(crate) checkpoint: CheckpointFingerprint,
    pub(crate) folders: FolderState,
}

impl ConnectedState {
    pub fn new(
        base_url: String,
        token: String,
        user_id: String,
        collection_id: String,
        vault_key: [u8; 32],
    ) -> Self {
        Self {
            base_url,
            token,
            user_id,
            collection_id,
            vault_key,
            object_map: HashMap::new(),
            pending_creates: HashMap::new(),
            max_version: 0,
            pull_cursor: 0,
            oversize_skip: HashMap::new(),
            storage: None,
            checkpoint: CheckpointFingerprint::Absent,
            folders: FolderState::default(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct DiskState<'state> {
    #[serde(default = "format_version")]
    version: u8,
    #[serde(default, serialize_with = "serialize_path_ordered_map")]
    object_map: Cow<'state, HashMap<String, ObjectState>>,
    #[serde(
        default,
        skip_serializing_if = "HashMap::is_empty",
        serialize_with = "serialize_path_ordered_map"
    )]
    pending_creates: Cow<'state, HashMap<String, PendingCreate>>,
    #[serde(default)]
    max_version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pull_cursor: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collection_id: Option<Cow<'state, str>>,
    #[serde(default)]
    folders: FolderState,
}

fn serialize_path_ordered_map<Value: Serialize, Output: Serializer>(
    map: &HashMap<String, Value>,
    serializer: Output,
) -> Result<Output::Ok, Output::Error> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by_key(|(name, _)| *name);
    serializer.collect_map(entries)
}

fn format_version() -> u8 {
    1
}

#[derive(Default)]
pub(crate) struct Loaded {
    pub object_map: HashMap<String, ObjectState>,
    pub pending_creates: HashMap<String, PendingCreate>,
    pub max_version: u64,
    pub pull_cursor: u64,
    pub checkpoint: CheckpointFingerprint,
    pub folders: FolderState,
}

pub(crate) fn state_path(root: &Path) -> PathBuf {
    root.join(STATE_FILE)
}

fn parse_disk_state(bytes: &[u8]) -> Option<DiskState<'static>> {
    serde_json::from_slice(bytes).ok()
}

/// Whether `root` holds a live sync checkpoint: it is connected to a sync
/// server, self-hosted or hosted. [`demote`] (sign out, disconnect) removes it.
/// An error is "cannot tell" (a folder that cannot be searched, or is gone),
/// never "no".
pub fn has_live_checkpoint(root: &Path) -> std::io::Result<bool> {
    if !root.try_exists()? {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    state_path(root).try_exists()
}

#[cfg(test)]
mod tests;
