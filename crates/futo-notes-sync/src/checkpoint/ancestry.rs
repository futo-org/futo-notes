use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use futo_notes_core::files::app_files::SYNC_ANCESTRY_FILE as ANCESTRY_FILE;
use futo_notes_core::files::vault_fs;
use serde::{Deserialize, Serialize};

use super::{parse_disk_state, state_path, DiskState, ObjectState};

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
    /// The folder records the demoted state knew, so a folder a peer deleted
    /// while this vault was disconnected is removed on reconnect.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    folders: BTreeMap<String, BTreeMap<String, u64>>,
}

pub(super) fn ancestry_path(root: &Path) -> PathBuf {
    root.join(ANCESTRY_FILE)
}

fn read_disk_state(root: &Path) -> Option<DiskState<'static>> {
    parse_disk_state(&std::fs::read(state_path(root)).ok()?)
}

fn read_ancestry(root: &Path) -> Option<DiskAncestry> {
    std::fs::read_to_string(ancestry_path(root))
        .ok()
        .and_then(|raw| serde_json::from_str::<DiskAncestry>(&raw).ok())
}

pub(crate) fn load_ancestry(root: &Path) -> HashMap<String, Ancestry> {
    read_ancestry(root)
        .map(|disk| disk.files)
        .unwrap_or_default()
}

/// Object id -> folder, for every folder record the demoted state knew.
pub(crate) fn load_folder_ancestry(root: &Path) -> HashMap<String, String> {
    read_ancestry(root)
        .map(|disk| {
            disk.folders
                .into_iter()
                .flat_map(|(folder, records)| {
                    records
                        .into_keys()
                        .map(move |object_id| (object_id, folder.clone()))
                })
                .collect()
        })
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

pub fn demote(root: &Path) -> Result<(), String> {
    let path = state_path(root);
    let Some(disk) = read_disk_state(root) else {
        return Ok(());
    };
    let files = ancestry_from_object_map(disk.object_map.into_owned());
    let ancestry = serde_json::to_string_pretty(&DiskAncestry {
        version: 1,
        files,
        folders: disk.folders.records,
    })
    .map_err(|e| e.to_string())?;
    // Ancestry is best-effort. Keeping the live map after disconnect is the
    // dangerous outcome because the next connection could turn local absence
    // into fleet-wide tombstones. Always remove live state even if ancestry
    // cannot be written.
    let _ =
        vault_fs::write_atomic_local_in_existing_parent(root, ANCESTRY_FILE, ancestry.as_bytes());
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
