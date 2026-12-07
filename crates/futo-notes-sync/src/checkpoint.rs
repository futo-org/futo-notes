use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::server::StorageBroker;

use futo_notes_core::files::vault_fs;
use futo_notes_core::files::write_atomic_text;
use serde::{Deserialize, Serialize, Serializer};

const STATE_FILE: &str = ".e2ee-state.json";
const ANCESTRY_FILE: &str = ".e2ee-ancestry.json";

/// Vaults whose last checkpoint write failed, so the file on disk may not be
/// durable yet. Only these pay a directory fsync on the skip-if-unchanged path:
/// on Apple platforms that fsync is a full flush, too dear for every no-op cycle.
static CHECKPOINT_UNSYNCED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn set_unsynced(root: &Path, unsynced: bool) {
    let mut roots = CHECKPOINT_UNSYNCED
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    roots.retain(|known| known != root);
    if unsynced {
        roots.push(root.to_path_buf());
    }
}

fn is_unsynced(root: &Path) -> bool {
    CHECKPOINT_UNSYNCED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|known| known == root)
}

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ancestry {
    pub object_id: String,
    pub hash: String,
}

#[derive(Serialize, Deserialize)]
struct DiskAncestry {
    version: u8,
    files: HashMap<String, Ancestry>,
}

#[derive(Default)]
pub(crate) struct Loaded {
    pub object_map: HashMap<String, ObjectState>,
    pub pending_creates: HashMap<String, PendingCreate>,
    pub max_version: u64,
    pub pull_cursor: u64,
}

pub(crate) fn state_path(root: &Path) -> PathBuf {
    root.join(STATE_FILE)
}

fn ancestry_path(root: &Path) -> PathBuf {
    root.join(ANCESTRY_FILE)
}

fn read_disk_state(root: &Path) -> Option<DiskState<'static>> {
    let raw = std::fs::read_to_string(state_path(root)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn read_legacy(root: &Path) -> Option<DiskState<'static>> {
    let raw = std::fs::read_to_string(root.join(".app-state.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let map = value.get("e2eeObjectMap")?.as_object()?;
    let object_map = map
        .iter()
        .filter_map(|(name, entry)| {
            serde_json::from_value(entry.clone())
                .ok()
                .map(|entry| (name.clone(), entry))
        })
        .collect();
    Some(DiskState {
        version: 1,
        object_map: Cow::Owned(object_map),
        pending_creates: Cow::default(),
        max_version: value
            .get("e2eeMaxVersion")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        pull_cursor: None,
        collection_id: value
            .get("e2eeCollectionId")
            .and_then(serde_json::Value::as_str)
            .map(|collection_id| Cow::Owned(collection_id.to_owned())),
    })
}

pub(crate) fn load(root: &Path, collection_id: &str) -> Loaded {
    let Some(disk) = read_disk_state(root).or_else(|| read_legacy(root)) else {
        return Loaded::default();
    };
    let has_data =
        disk.max_version != 0 || !disk.object_map.is_empty() || !disk.pending_creates.is_empty();
    if has_data && disk.collection_id.as_deref() != Some(collection_id) {
        let _ = demote(root);
        return Loaded::default();
    }
    Loaded {
        object_map: disk.object_map.into_owned(),
        pending_creates: disk.pending_creates.into_owned(),
        max_version: disk.max_version,
        pull_cursor: disk.pull_cursor.unwrap_or(0),
    }
}

pub(crate) fn save(root: &Path, state: &ConnectedState) -> Result<(), String> {
    let disk = DiskState {
        version: 1,
        object_map: Cow::Borrowed(&state.object_map),
        pending_creates: Cow::Borrowed(&state.pending_creates),
        max_version: state.max_version,
        pull_cursor: Some(state.pull_cursor),
        collection_id: Some(Cow::Borrowed(&state.collection_id)),
    };
    let json = serde_json::to_string_pretty(&disk).map_err(|e| e.to_string())?;
    let path = state_path(root);
    // Every cycle ends with a save, and a push and a pull each save once, so a
    // no-op cycle (the ~95% case: safety poll, echo of a remote change already
    // applied) rewrote this ~1 MB file twice — serialize, temp file, fsync,
    // rename, directory fsync — to land bytes identical to the ones already
    // there. Comparing against the file on disk (not against the previous
    // in-memory state) keeps every durability property: a missing, stale, or
    // torn file never matches and is rewritten as before.
    if std::fs::read(&path).is_ok_and(|current| current == json.as_bytes()) {
        // Identical bytes normally mean a clean earlier write, already durable.
        // After one that failed (its directory fsync, say) they were installed
        // but never synced, and acknowledging them takes the fsync they missed.
        if is_unsynced(root) {
            vault_fs::sync_parent_local(root, STATE_FILE)?;
            set_unsynced(root, false);
        }
        return Ok(());
    }
    let written = write_atomic_text(&path, &json);
    set_unsynced(root, written.is_err());
    written
}

pub(crate) fn load_ancestry(root: &Path) -> HashMap<String, Ancestry> {
    std::fs::read_to_string(ancestry_path(root))
        .ok()
        .and_then(|raw| serde_json::from_str::<DiskAncestry>(&raw).ok())
        .map(|disk| disk.files)
        .unwrap_or_default()
}

fn ancestry_from_object_map(object_map: HashMap<String, ObjectState>) -> HashMap<String, Ancestry> {
    object_map
        .into_iter()
        .filter_map(|(name, entry)| {
            entry.hash.map(|hash| {
                (
                    name,
                    Ancestry {
                        object_id: entry.object_id,
                        hash,
                    },
                )
            })
        })
        .collect()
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

pub fn demote(root: &Path) -> Result<(), String> {
    let path = state_path(root);
    let Some(disk) = read_disk_state(root) else {
        return Ok(());
    };
    let files = ancestry_from_object_map(disk.object_map.into_owned());
    let ancestry = serde_json::to_string_pretty(&DiskAncestry { version: 1, files })
        .map_err(|e| e.to_string())?;
    // Ancestry is best-effort. Keeping the live map after disconnect is the
    // dangerous outcome because the next connection could turn local absence
    // into fleet-wide tombstones. Always remove live state even if ancestry
    // cannot be written.
    let _ = write_atomic_text(&ancestry_path(root), &ancestry);
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    // Pending local renames named paths of the checkpoint just removed; they
    // must never bind to an equal path in whatever connects next.
    futo_notes_core::files::rename_journal::set_rename_scope(root, None)
}

pub(crate) fn clear_ancestry(root: &Path) {
    let _ = std::fs::remove_file(ancestry_path(root));
}

#[cfg(test)]
mod tests;
