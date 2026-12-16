//! Recording this device's new folders and deleting the records of gone ones.

use super::*;

pub(super) fn push_failure(
    context: &mut PushContext<'_>,
    folder: &str,
    kind: FailureKind,
    status: Option<u16>,
    error: String,
) {
    context.summary.decide_with(
        SyncPhase::Push,
        folder,
        decision::FAILED,
        if kind == FailureKind::Delete {
            reason::LOCAL_FOLDER_GONE
        } else {
            reason::NEW_LOCAL_FOLDER
        },
        error.clone(),
    );
    context.summary.failures.push(SyncFailure {
        filename: folder.to_owned(),
        kind,
        status_code: status,
        detail: Some(error),
    });
}

pub(super) async fn create_record(context: &mut PushContext<'_>, folder: &str, mutation_id: &str) {
    let ciphertext = match encrypt(
        &context.state.vault_key,
        &record_name(folder),
        RECORD_CONTENT,
    ) {
        Ok(ciphertext) => ciphertext,
        Err(error) => {
            push_failure(context, folder, FailureKind::Upload, None, error.message());
            return;
        }
    };
    match context
        .http
        .create_object(&context.state.collection_id, mutation_id, ciphertext)
        .await
    {
        Ok(created) => {
            let write = created.write;
            context.state.max_version = context.state.max_version.max(write.collection_version);
            context.state.folders.pending.remove(folder);
            if write.object.deleted {
                // A replay of a create a peer has since deleted: that delete
                // is the newer change, so it applies here as a pulled one would.
                match remove_if_only_junk(context.root, folder, context.pre_write) {
                    Ok(RemoveOutcome::Removed) => context.summary.local_writes_applied += 1,
                    Ok(RemoveOutcome::Absent | RemoveOutcome::Kept) => {}
                    Err(error) => push_failure(context, folder, FailureKind::Upload, None, error),
                }
                return;
            }
            context
                .state
                .folders
                .records
                .entry(folder.to_owned())
                .or_default()
                .insert(write.object.id, write.object.version);
            context.summary.decide(
                SyncPhase::Push,
                folder,
                decision::FOLDER_RECORDED,
                reason::NEW_LOCAL_FOLDER,
            );
        }
        Err(error) => push_failure(
            context,
            folder,
            FailureKind::Upload,
            error.status,
            error.message,
        ),
    }
}

/// Delete one record. A record that is already gone counts as deleted.
pub(super) async fn delete_record(
    context: &mut PushContext<'_>,
    object_id: &str,
    version: u64,
) -> Result<(), (Option<u16>, String)> {
    let collection = context.state.collection_id.clone();
    let mut version = version;
    for _ in 0..2 {
        match context
            .http
            .delete_object(&collection, object_id, version)
            .await
        {
            Ok(Mutation::Written(write)) => {
                context.state.max_version = context.state.max_version.max(write.collection_version);
                return Ok(());
            }
            Ok(Mutation::Conflict(conflict)) => {
                match context.http.object(&collection, object_id).await {
                    Ok(object) if object.deleted => return Ok(()),
                    Ok(_) => version = conflict.current_version,
                    Err(error) if error.status == Some(404) => return Ok(()),
                    Err(error) => return Err((error.status, error.message)),
                }
            }
            Err(error) if error.status == Some(404) => return Ok(()),
            Err(error) => return Err((error.status, error.message)),
        }
    }
    Err((None, format!("folder record {object_id} kept changing")))
}

/// Recheck, under the vault guard, that a recorded folder is really gone: the
/// push scan takes no guard, so its "missing" may be stale.
pub(super) fn still_missing(root: &Path, folder: &str) -> Result<bool, String> {
    let _vault_mutation = vault_mutation_guard()?;
    exact_folder_exists(root, folder).map(|present| !present)
}

/// Push this device's folder changes: record each new folder, delete the
/// records of each folder removed here. Does nothing before adoption.
pub(in crate::sync) async fn push_folders(
    context: &mut PushContext<'_>,
    local: &BTreeSet<String>,
) -> Result<(), SyncErrorKind> {
    if !context.state.folders.adopted {
        return Ok(());
    }
    let mut to_create: Vec<String> = context.state.folders.pending.keys().cloned().collect();
    let mut new_pending = false;
    for folder in local {
        let recorded = context
            .state
            .folders
            .records
            .get(folder)
            .is_some_and(|records| !records.is_empty());
        if recorded || context.state.folders.pending.contains_key(folder) {
            continue;
        }
        context
            .state
            .folders
            .pending
            .insert(folder.clone(), uuid::Uuid::now_v7().to_string());
        to_create.push(folder.clone());
        new_pending = true;
    }
    // Persist the mutation ids before sending, so a create whose response is
    // lost replays under the same id instead of recording the folder twice.
    if new_pending {
        (context.save_checkpoint)(context.root, context.state).map_err(SyncErrorKind::Io)?;
    }
    for folder in to_create {
        let Some(mutation_id) = context.state.folders.pending.get(&folder).cloned() else {
            continue;
        };
        create_record(context, &folder, &mutation_id).await;
    }

    let mut gone: Vec<String> = context
        .state
        .folders
        .records
        .keys()
        .filter(|folder| !local.contains(*folder))
        .cloned()
        .collect();
    // Deepest first, so a peer that pulls between two of these deletes sees a
    // child gone before its parent, never a parent gone while its child lives:
    // that peer keeps the parent (content wins), then records it again.
    gone.sort_by(|left, right| depth(right).cmp(&depth(left)).then_with(|| left.cmp(right)));
    for folder in gone {
        match still_missing(context.root, &folder) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) => {
                push_failure(context, &folder, FailureKind::Delete, None, error);
                continue;
            }
        }
        let records: Vec<(String, u64)> = context.state.folders.records[&folder]
            .iter()
            .map(|(id, version)| (id.clone(), *version))
            .collect();
        for (object_id, version) in records {
            // A delete is only what the user did if the map still describes this
            // folder; a folder swapped since the scan lacks folders nobody deleted.
            require_folder_checkpoint(context.root, context.state)?;
            match delete_record(context, &object_id, version).await {
                Ok(()) => {
                    if let Some(records) = context.state.folders.records.get_mut(&folder) {
                        records.remove(&object_id);
                    }
                }
                Err((status, error)) => {
                    push_failure(context, &folder, FailureKind::Delete, status, error)
                }
            }
        }
        if context
            .state
            .folders
            .records
            .get(&folder)
            .is_some_and(|records| records.is_empty())
        {
            context.state.folders.records.remove(&folder);
            context.summary.decide(
                SyncPhase::Push,
                &folder,
                decision::FOLDER_RECORD_DELETED,
                reason::LOCAL_FOLDER_GONE,
            );
        }
    }
    Ok(())
}
