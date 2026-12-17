use std::borrow::Cow;
use std::path::Path;

use futo_notes_core::files::app_files::LEGACY_SYNC_STATE_FILE;

use super::{DiskState, FolderState};

pub(super) fn read_legacy(root: &Path) -> Option<DiskState<'static>> {
    let raw = std::fs::read_to_string(root.join(LEGACY_SYNC_STATE_FILE)).ok()?;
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
        folders: FolderState::default(),
    })
}
