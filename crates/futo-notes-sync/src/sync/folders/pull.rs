//! Applying pulled folder records and their deletions.

use super::*;
use crate::sync::outcome::note_id;
use crate::sync::RenamePair;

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
        let target = disk_folder_for(root, &folder)?;
        if !is_local_folder(root, &target)? {
            if vault_fs::exists(root, &target)? {
                return Err(format!("a file stands where folder {folder} belongs"));
            }
            pre_write(&target);
            vault_fs::create_dir_all(root, &target)?;
            created = true;
        }
        let spelled = on_disk_spelling(root, &target)?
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

/// Where `folder` goes when its remaining records name `spelling`: the leaf
/// takes that spelling, the directories above it stay as this disk holds them.
/// Their own records settle their spelling, and a respell of one takes
/// everything below it along ([`rekey_below`]).
fn respelled_leaf(folder: &str, spelling: &str) -> String {
    let leaf = spelling.rsplit('/').next().unwrap_or(spelling);
    match folder.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{leaf}"),
        None => leaf.to_owned(),
    }
}

/// `from` was respelled to `to` on disk, with everything inside it: every
/// name this checkpoint holds under `from` follows, so the next scan finds
/// each folder and note where the checkpoint says. A record whose own
/// spelling is now the key it is filed under no longer differs from the disk.
/// Each note is reported as renamed, so a shell's list and an open editor
/// follow it: no content changed, so nothing else would tell them.
fn rekey_below(state: &mut ConnectedState, from: &str, to: &str, summary: &mut SyncSummary) {
    let moved = |name: &str| -> Option<String> {
        if name == from {
            Some(to.to_owned())
        } else {
            name.strip_prefix(from)
                .and_then(|rest| rest.strip_prefix('/'))
                .map(|rest| format!("{to}/{rest}"))
        }
    };
    let folders = &mut state.folders;
    let keys: Vec<String> = folders
        .records
        .keys()
        .filter(|key| moved(key).is_some())
        .cloned()
        .collect();
    for key in keys {
        let renamed = moved(&key).unwrap_or_else(|| key.clone());
        let records = folders.records.remove(&key).unwrap_or_default();
        for id in records.keys() {
            if folders.spellings.get(id) == Some(&renamed) {
                folders.spellings.remove(id);
            }
        }
        folders.records.entry(renamed).or_default().extend(records);
    }
    let pending: Vec<String> = folders
        .pending
        .keys()
        .filter(|key| moved(key).is_some())
        .cloned()
        .collect();
    for key in pending {
        if let (Some(renamed), Some(mutation)) = (moved(&key), folders.pending.remove(&key)) {
            folders.pending.insert(renamed, mutation);
        }
    }
    let prefix = format!("{from}/");
    let notes: Vec<String> = state
        .object_map
        .keys()
        .filter(|name| name.starts_with(&prefix))
        .cloned()
        .collect();
    for name in notes {
        if let (Some(renamed), Some(entry)) = (moved(&name), state.object_map.remove(&name)) {
            summary.deleted_ids.push(note_id(&name));
            summary.peer_deleted_ids.push(note_id(&name));
            summary.renamed.push(RenamePair {
                from_id: note_id(&name),
                to_id: note_id(&renamed),
            });
            state.object_map.insert(renamed, entry);
        }
    }
    let skipped: Vec<String> = state
        .oversize_skip
        .keys()
        .filter(|name| name.starts_with(&prefix))
        .cloned()
        .collect();
    for name in skipped {
        if let (Some(renamed), Some(entry)) = (moved(&name), state.oversize_skip.remove(&name)) {
            state.oversize_skip.insert(renamed, entry);
        }
    }
}

/// Take the spelling the records still alive name for `folder`'s directory,
/// once `leaving` is gone, and re-file everything that lived under it.
fn respell_folder(
    state: &mut ConnectedState,
    root: &Path,
    folder: &str,
    leaving: &str,
    spelling: &str,
    pre_write: &PreWrite,
    summary: &mut SyncSummary,
) -> Result<(), String> {
    let target = respelled_leaf(folder, spelling);
    let changed = if target == folder {
        false
    } else {
        respell(root, folder, &target, pre_write)?
    };
    if let Some(records) = state.folders.records.get_mut(folder) {
        records.remove(leaving);
    }
    state.folders.spellings.remove(leaving);
    if target != folder {
        rekey_below(state, folder, &target, summary);
    }
    if changed {
        summary.local_writes_applied += 1;
        summary.decide_with(
            SyncPhase::Pull,
            folder,
            decision::FOLDER_RENAMED,
            reason::REMOTE_RECORD_DELETED,
            target,
        );
    }
    Ok(())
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
        // An earlier removal may have respelled this folder's directory, which
        // re-files its records: the record's current key is where it lives now.
        let folder =
            record_folder_of(state, &removal.object_id).unwrap_or_else(|| removal.folder.clone());
        let fail = |summary: &mut SyncSummary, failed: &mut Vec<u64>, error: String| {
            local_failure(summary, &folder, reason::REMOTE_RECORD_DELETED, error);
            failed.push(removal.change_seq);
        };
        let recorded = state.folders.records.get(&folder);
        if recorded.is_some_and(|records| !records.contains_key(&removal.object_id)) {
            // A record this device never filed (known only from the ancestry a
            // disconnect left): nothing of it to remove, but the live records
            // that took its place may name another spelling of the directory.
            if let Some(spelling) = respelling_for(state, &folder, &removal.object_id) {
                if let Err(error) = respell_folder(
                    state,
                    root,
                    &folder,
                    &removal.object_id,
                    &spelling,
                    pre_write,
                    summary,
                ) {
                    fail(summary, &mut failed, error);
                }
            }
            continue;
        }
        let others_live = recorded.is_some_and(|records| records.len() > 1);
        if others_live {
            if let Some(spelling) = respelling_for(state, &folder, &removal.object_id) {
                if let Err(error) = respell_folder(
                    state,
                    root,
                    &folder,
                    &removal.object_id,
                    &spelling,
                    pre_write,
                    summary,
                ) {
                    fail(summary, &mut failed, error);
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
