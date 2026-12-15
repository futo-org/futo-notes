use std::path::Path;

use crate::checkpoint::ConnectedState;
use crate::server::Object;

use super::super::object_map::mapped_name;
use super::super::vault;
use super::PullCursor;

/// A note this batch wrote that the folder no longer holds (it was swapped
/// mid-batch) is left unmapped and its change unclaimed: saved, the mapping
/// would read as a local delete and remove the note from the server.
pub(super) fn unmap_writes_missing_from_folder(
    state: &mut ConnectedState,
    root: &Path,
    cursor: &mut PullCursor,
    written: &[Object],
) {
    for object in written {
        let Some(name) = mapped_name(state, &object.id) else {
            continue;
        };
        if vault::content_hash(root, &name).is_some() {
            continue;
        }
        state.object_map.remove(&name);
        cursor.fail(object.change_seq);
    }
}
