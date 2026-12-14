use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Vaults whose last checkpoint write failed, so the file on disk may not be
/// durable yet. Only these pay a directory fsync on the skip-if-unchanged path:
/// on Apple platforms that fsync is a full flush, too dear for every no-op cycle.
static CHECKPOINT_UNSYNCED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub(super) fn set_unsynced(root: &Path, unsynced: bool) {
    let mut roots = CHECKPOINT_UNSYNCED
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    roots.retain(|known| known != root);
    if unsynced {
        roots.push(root.to_path_buf());
    }
}

pub(super) fn is_unsynced(root: &Path) -> bool {
    CHECKPOINT_UNSYNCED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|known| known == root)
}
