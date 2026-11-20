//! Applying pulled folder records and their deletions.

use super::*;

/// Honour one pulled record: make its folder here and remember the record,
/// filed under the spelling this disk holds. An error leaves the record
/// unremembered — a remembered record whose folder is missing reads as a local
/// delete on the next push — and the caller holds the pull cursor so the next
/// pull tries again.
pub(in crate::sync) fn apply_record(
    state: &mut ConnectedState,
    root: &Path,
    object: &Object,
    name: &str,
    pre_write: &PreWrite,
    summary: &mut SyncSummary,
) -> Result<(), (String, String)> {
    let folder = match parse_record_name(name) {
        RecordName::Folder(folder) => folder,
        RecordName::NotARecord => return Ok(()),
        RecordName::Unusable => {
            summary.decide(
                SyncPhase::Pull,
                name,
                decision::IGNORED,
                reason::UNUSABLE_RECORD,
            );
            return Ok(());
        }
    };
    if is_known_record(state, &object.id) {
        return Ok(());
    }
    let placed = (|| {
        let _vault_mutation = vault_mutation_guard()?;
        let mut created = false;
        if !is_local_folder(root, &folder)? {
            if vault_fs::exists(root, &folder)? {
                return Err(format!("a file stands where folder {folder} belongs"));
            }
            pre_write(&folder);
            vault_fs::create_dir_all(root, &folder)?;
            created = true;
        }
        let spelled = on_disk_spelling(root, &folder)?
            .ok_or_else(|| format!("folder {folder} is not on disk after creating it"))?;
        Ok((created, spelled))
    })();
    let (created, spelled) = placed.map_err(|error| (folder.clone(), error))?;
    if created {
        summary.local_writes_applied += 1;
        summary.decide(
            SyncPhase::Pull,
            &folder,
            decision::FOLDER_CREATED,
            reason::REMOTE_RECORD,
        );
    }
    if spelled != folder {
        state
            .folders
            .spellings
            .insert(object.id.clone(), folder.clone());
    }
    state
        .folders
        .records
        .entry(spelled)
        .or_default()
        .insert(object.id.clone(), object.version);
    Ok(())
}

/// A pulled record deletion, held until every note change in the same pull
/// has landed. `folder` is where this device files the record; a record known
/// only from the ancestry a disconnect left has no entry in `records`.
#[derive(Debug, Clone)]
pub(in crate::sync) struct Removal {
    pub(super) folder: String,
    pub(super) object_id: String,
    pub(super) change_seq: u64,
}

pub(in crate::sync) fn removal_for(
    state: &ConnectedState,
    ancestry: &HashMap<String, String>,
    object: &Object,
) -> Option<Removal> {
    record_folder_of(state, &object.id)
        .or_else(|| ancestry.get(&object.id).cloned())
        .map(|folder| Removal {
            folder,
            object_id: object.id.clone(),
            change_seq: object.change_seq,
        })
}

/// After a record leaves a folder filed under another spelling, every record
/// still there may name one other spelling — a case-only rename arriving on a
/// case-insensitive disk. The directory then takes that spelling.
pub(super) fn respelling_for(
    state: &ConnectedState,
    folder: &str,
    leaving: &str,
) -> Option<String> {
    let remaining = state.folders.records.get(folder)?;
    let mut spellings = remaining
        .keys()
        .filter(|id| id.as_str() != leaving)
        .map(|id| state.folders.spellings.get(id));
    let first = spellings.next()??.clone();
    spellings
        .all(|other| other == Some(&first))
        .then_some(first)
        .filter(|spelling| spelling != folder)
}

/// Apply this pull's record deletions, deepest folder first so a removed
/// child empties its parent. A folder still recorded by another live record,
/// or by a create this device has in flight, stays. A removal that fails
/// keeps its record and returns its change so the pull cursor holds there.
pub(in crate::sync) fn apply_removals(
    state: &mut ConnectedState,
    root: &Path,
    mut removals: Vec<Removal>,
    pre_write: &PreWrite,
    summary: &mut SyncSummary,
) -> Vec<u64> {
    removals.sort_by(|left, right| {
        depth(&right.folder)
            .cmp(&depth(&left.folder))
            .then_with(|| left.folder.cmp(&right.folder))
    });
    let mut failed = Vec::new();
    for removal in removals {
        let folder = removal.folder.clone();
        let fail = |summary: &mut SyncSummary, failed: &mut Vec<u64>, error: String| {
            local_failure(summary, &folder, reason::REMOTE_RECORD_DELETED, error);
            failed.push(removal.change_seq);
        };
        let recorded = state.folders.records.get(&folder);
        if recorded.is_some_and(|records| !records.contains_key(&removal.object_id)) {
            continue;
        }
        let others_live = recorded.is_some_and(|records| records.len() > 1);
        if others_live {
            if let Some(spelling) = respelling_for(state, &folder, &removal.object_id) {
                match respell(root, &folder, &spelling, pre_write) {
                    Ok(changed) => {
                        let mut records = state.folders.records.remove(&folder).unwrap_or_default();
                        records.remove(&removal.object_id);
                        for id in records.keys() {
                            state.folders.spellings.remove(id);
                        }
                        state.folders.records.insert(spelling.clone(), records);
                        if changed {
                            summary.local_writes_applied += 1;
                            summary.decide_with(
                                SyncPhase::Pull,
                                &folder,
                                decision::FOLDER_RENAMED,
                                reason::REMOTE_RECORD_DELETED,
                                spelling,
                            );
                        }
                    }
                    Err(error) => fail(summary, &mut failed, error),
                }
                continue;
            }
            if let Some(records) = state.folders.records.get_mut(&folder) {
                records.remove(&removal.object_id);
            }
            state.folders.spellings.remove(&removal.object_id);
            continue;
        }
        let outcome = if state.folders.pending.contains_key(&folder) {
            Ok(RemoveOutcome::Kept)
        } else {
            remove_if_only_junk(root, &folder, pre_write)
        };
        match outcome {
            Ok(outcome) => {
                state.folders.records.remove(&folder);
                state.folders.spellings.remove(&removal.object_id);
                match outcome {
                    RemoveOutcome::Removed => {
                        summary.local_writes_applied += 1;
                        summary.decide(
                            SyncPhase::Pull,
                            &folder,
                            decision::FOLDER_REMOVED,
                            reason::REMOTE_RECORD_DELETED,
                        );
                    }
                    RemoveOutcome::Absent => {}
                    RemoveOutcome::Kept => summary.decide(
                        SyncPhase::Pull,
                        &folder,
                        decision::FOLDER_KEPT,
                        reason::FOLDER_HOLDS_CONTENT,
                    ),
                }
            }
            Err(error) => fail(summary, &mut failed, error),
        }
    }
    failed
}
