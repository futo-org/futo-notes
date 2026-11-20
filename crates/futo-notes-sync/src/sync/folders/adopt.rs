//! An updated vault's one-time read of the server's folder records.

use super::*;

/// Read every folder record on the server once, creating each recorded folder
/// that is missing here. Marks the vault adopted only when every candidate
/// object was read, so a record this device never learned cannot outlive a
/// delete made here.
pub(in crate::sync) async fn adopt(
    http: &Http,
    state: &mut ConnectedState,
    root: &Path,
    pre_write: &PreWrite,
    summary: &mut SyncSummary,
) -> Result<(), SyncErrorKind> {
    let objects = http
        .objects(&state.collection_id, 0)
        .await
        .map_err(crate::session::connect::collection_error)?;
    let mapped: HashSet<&str> = state
        .object_map
        .values()
        .map(|entry| entry.object_id.as_str())
        .collect();
    let candidates: Vec<Object> = objects
        .into_iter()
        .filter(|object| !object.deleted)
        .filter(|object| !mapped.contains(object.id.as_str()))
        .filter(|object| !is_known_record(state, &object.id))
        .collect();
    let vault_key = state.vault_key;
    let mut complete = true;
    download_stage(http, &vault_key, candidates, &|_| {}, |downloaded| {
        for (object, result) in downloaded {
            match result {
                Ok(remote) => {
                    if let Err((folder, error)) =
                        apply_record(state, root, &object, &remote.name, pre_write, summary)
                    {
                        local_failure(summary, &folder, reason::NOT_A_FOLDER, error);
                    }
                }
                // A transfer failure is retried by adopting again next cycle;
                // an object that is gone or cannot be read never will be, and
                // must not hold folder push off forever.
                Err(failure)
                    if failure.kind == FailureKind::Download
                        && !matches!(failure.status_code, Some(404 | 410)) =>
                {
                    complete = false
                }
                Err(_) => {}
            }
        }
        Ok(())
    })
    .await?;
    state.folders.adopted = complete;
    Ok(())
}
