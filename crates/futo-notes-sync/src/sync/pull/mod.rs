use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::checkpoint::{self, Ancestry, ConnectedState, ObjectState};
use crate::server::Object;
use crate::session::connect::{client, collection_error};

use super::encrypted_note::RemoteNote;
use super::ended_by_swap::{ended_by_swap, StoppedStep};
use super::object_map::{mapped_name, object_is_current};
use super::outcome::{append_derived_renames, record_checkpoint_failure};
use super::tombstones::{apply_tombstone, recover_stale_claims};
use super::transfer::download_executor::download_stage;
use super::{
    decision, CycleFailure, FailureKind, PreWrite, Progress, SaveCheckpoint, SyncErrorKind,
    SyncFailure, SyncPhase, SyncSummary,
};
use missing_writes::unmap_writes_missing_from_folder;

mod apply_remote;
mod missing_writes;
#[cfg(test)]
mod tests;

pub(super) use apply_remote::apply_remote;

struct PullCursor {
    highest: u64,
    lowest_failed: Option<u64>,
}

impl PullCursor {
    fn new(since: u64) -> Self {
        Self {
            highest: since,
            lowest_failed: None,
        }
    }

    fn observe(&mut self, change_seq: u64) {
        self.highest = self.highest.max(change_seq);
    }

    fn fail(&mut self, change_seq: u64) {
        self.lowest_failed = Some(
            self.lowest_failed
                .map_or(change_seq, |current| current.min(change_seq)),
        );
    }

    fn value(&self) -> u64 {
        cap_cursor(self.highest, self.lowest_failed)
    }

    fn has_failures(&self) -> bool {
        self.lowest_failed.is_some()
    }
}

struct PullContext<'a> {
    state: &'a mut ConnectedState,
    root: &'a Path,
    ancestry: &'a HashMap<String, Ancestry>,
    bootstrap: bool,
    pre_write: &'a PreWrite,
    summary: &'a mut SyncSummary,
    cursor: &'a mut PullCursor,
    /// Folder record deletions, applied after every note change of the pull.
    folder_removals: &'a mut Vec<super::folders::Removal>,
    /// Object id → folder, for the records a disconnect demoted to ancestry.
    folder_ancestry: &'a HashMap<String, String>,
}

/// A local write failed after the blob was already downloaded and decrypted:
/// no permission, a read-only mount, a full disk, a symlink or a plain file
/// where a folder belongs, or a local edit that landed mid-pull. None of them is
/// a download failure (github#44). The engine's own error text goes to the
/// journal, which nothing else records. A vault folder gone by now never lands
/// here: the batch's checkpoint save stops the pull with
/// [`SyncErrorKind::VaultMissing`].
fn record_apply_failure(
    context: &mut PullContext<'_>,
    object: &Object,
    filename: String,
    error: String,
) {
    context.cursor.fail(object.change_seq);
    context.summary.decide_with(
        SyncPhase::Pull,
        &filename,
        decision::FAILED,
        apply_remote::reason::APPLY_ERROR,
        error.clone(),
    );
    context.summary.failures.push(SyncFailure {
        filename,
        kind: FailureKind::LocalApply,
        status_code: None,
        detail: Some(error),
    });
}

pub(super) mod reason {
    pub(super) const DOWNLOAD_FAILED: &str = "download_failed";
}

fn apply_live_object(
    context: &mut PullContext<'_>,
    object: &Object,
    downloaded: Result<RemoteNote, SyncFailure>,
) {
    let existing_name = mapped_name(context.state, &object.id);
    if existing_name
        .as_ref()
        .is_some_and(|name| object_is_current(&context.state.object_map[name], object))
    {
        return;
    }

    match downloaded {
        Ok(remote)
            if super::folders::parse_record_name(&remote.name)
                != super::folders::RecordName::NotARecord =>
        {
            if let Err((folder, error)) = super::folders::apply_record(
                context.state,
                context.root,
                object,
                &remote.name,
                context.pre_write,
                context.summary,
            ) {
                record_apply_failure(context, object, folder, error);
            }
        }
        Ok(remote) => {
            if let Err(error) = apply_remote(
                context.state,
                context.root,
                &remote,
                context.ancestry,
                context.bootstrap,
                context.pre_write,
                context.summary,
            ) {
                record_apply_failure(context, object, remote.name, error);
            }
        }
        Err(mut failure) => {
            if let Some(existing_name) = existing_name {
                failure.filename = existing_name;
                if failure.kind != FailureKind::Rejected {
                    context.cursor.fail(object.change_seq);
                }
            } else {
                context.cursor.fail(object.change_seq);
            }
            // A download or decrypt failure journaled nothing at all, so the
            // one channel built to answer "why is that note not on this device"
            // was silent for the two causes it was most needed for. The status
            // is the fallback when the transport gave no message.
            let detail = failure.detail.clone().unwrap_or_else(|| {
                failure
                    .status_code
                    .map_or_else(|| failure.kind.as_str().to_owned(), |s| format!("HTTP {s}"))
            });
            context.summary.decide_with(
                SyncPhase::Pull,
                &failure.filename,
                decision::FAILED,
                reason::DOWNLOAD_FAILED,
                detail,
            );
            context.summary.failures.push(failure);
        }
    }
}

fn observe_remote_changes(cursor: &mut PullCursor, objects: &[Object]) {
    for object in objects {
        cursor.observe(object.change_seq);
    }
}

/// A vault folder gone by a pull's checkpoint is the missing folder it is, not
/// an I/O fault: the save does not recreate it.
fn save_pull_checkpoint(root: &Path, state: &mut ConnectedState) -> Result<(), SyncErrorKind> {
    checkpoint::save(root, state).map_err(|error| checkpoint::vault_folder_error(root, error))
}

fn apply_remote_tombstones(
    context: &mut PullContext<'_>,
    objects: &[Object],
    restart_cursor: u64,
    protected_paths: &HashSet<String>,
) -> Result<(), SyncErrorKind> {
    for object in objects.iter().filter(|object| object.deleted) {
        if let Some(removal) =
            super::folders::removal_for(context.state, context.folder_ancestry, object)
        {
            context.folder_removals.push(removal);
            continue;
        }
        if mapped_name(context.state, &object.id)
            .is_some_and(|name| protected_paths.contains(&name))
        {
            context.cursor.fail(object.change_seq);
            continue;
        }
        if let Err(error) = apply_tombstone(
            context.state,
            context.root,
            object,
            context.ancestry,
            context.pre_write,
            context.summary,
        ) {
            record_apply_failure(context, object, String::new(), error);
        }
        context.state.pull_cursor = restart_cursor;
        save_pull_checkpoint(context.root, context.state)?;
    }
    Ok(())
}

fn pending_live_downloads(
    state: &ConnectedState,
    objects: &[Object],
    protected_paths: &HashSet<String>,
    cursor: &mut PullCursor,
) -> Vec<Object> {
    objects
        .iter()
        .filter(|object| !object.deleted)
        .filter(|object| !super::folders::is_known_record(state, &object.id))
        .filter(|object| {
            let Some(name) = mapped_name(state, &object.id) else {
                return true;
            };
            if object_is_current(&state.object_map[&name], object) {
                return false;
            }
            if protected_paths.contains(&name) {
                cursor.fail(object.change_seq);
                return false;
            }
            true
        })
        .cloned()
        .collect()
}

fn apply_completed_downloads(
    context: &mut PullContext<'_>,
    completed: Vec<(Object, Result<RemoteNote, SyncFailure>)>,
) {
    let mut written = Vec::new();
    for (object, downloaded) in completed {
        let before = mapped_entry(context.state, &object.id);
        apply_live_object(context, &object, downloaded);
        if mapped_entry(context.state, &object.id) != before {
            written.push(object);
        }
    }
    unmap_writes_missing_from_folder(context.state, context.root, context.cursor, &written);
}

fn mapped_entry(state: &ConnectedState, object_id: &str) -> Option<(String, ObjectState)> {
    let name = mapped_name(state, object_id)?;
    let entry = state.object_map[&name].clone();
    Some((name, entry))
}

pub(crate) async fn pull(
    state: &ConnectedState,
    root: &Path,
    since: u64,
    progress: &Progress,
    pre_write: &PreWrite,
) -> Result<(SyncSummary, ConnectedState), SyncErrorKind> {
    pull_with_checkpoint(state, root, since, progress, pre_write, &checkpoint::save).await
}

pub(crate) async fn pull_with_checkpoint(
    state: &ConnectedState,
    root: &Path,
    since: u64,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
) -> Result<(SyncSummary, ConnectedState), SyncErrorKind> {
    let clients = crate::server::HttpClients::new().map_err(super::connect::http_error)?;
    let http = client(&clients, state)?;
    pull_with_checkpoint_protected_client(
        &http,
        state,
        root,
        since,
        progress,
        pre_write,
        save_checkpoint,
        &HashSet::new(),
    )
    .await
    .map_err(|failure| failure.kind)
}

#[allow(clippy::result_large_err)]
pub(super) async fn pull_with_checkpoint_client(
    http: &crate::server::Http,
    state: &ConnectedState,
    root: &Path,
    since: u64,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    pull_with_checkpoint_protected_client(
        http,
        state,
        root,
        since,
        progress,
        pre_write,
        save_checkpoint,
        &HashSet::new(),
    )
    .await
}

#[allow(clippy::too_many_arguments, clippy::result_large_err)]
pub(super) async fn pull_with_checkpoint_protected_client(
    http: &crate::server::Http,
    state: &ConnectedState,
    root: &Path,
    since: u64,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    protected_paths: &HashSet<String>,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    recover_stale_claims(root, pre_write);
    super::folders::recover_interrupted_respells(root, pre_write).map_err(|error| {
        CycleFailure {
            kind: SyncErrorKind::Io(error),
            state: state.clone(),
        }
    })?;
    let objects = match http.objects(&state.collection_id, since).await {
        Ok(objects) => objects,
        Err(error) => {
            return Err(CycleFailure {
                kind: collection_error(error),
                state: state.clone(),
            })
        }
    };
    let ancestry = checkpoint::load_ancestry(root);
    let folder_ancestry = checkpoint::load_folder_ancestry(root);
    let bootstrap = state.object_map.is_empty() && since == 0;
    let mut next = state.clone();
    let mut summary = SyncSummary::default();
    let mut cursor = PullCursor::new(since);
    let mut folder_removals = Vec::new();
    observe_remote_changes(&mut cursor, &objects);
    let tombstones = apply_remote_tombstones(
        &mut PullContext {
            state: &mut next,
            root,
            ancestry: &ancestry,
            bootstrap,
            pre_write,
            summary: &mut summary,
            cursor: &mut cursor,
            folder_removals: &mut folder_removals,
            folder_ancestry: &folder_ancestry,
        },
        &objects,
        since,
        protected_paths,
    );
    if let Err(kind) = tombstones {
        let stopped = StoppedStep {
            kind,
            summary,
            reached: next,
        };
        return ended_by_swap(root, state, stopped);
    }

    let pending_downloads = pending_live_downloads(&next, &objects, protected_paths, &mut cursor);
    let vault_key = next.vault_key;
    let downloaded = download_stage(http, &vault_key, pending_downloads, progress, |completed| {
        apply_completed_downloads(
            &mut PullContext {
                state: &mut next,
                root,
                ancestry: &ancestry,
                bootstrap,
                pre_write,
                summary: &mut summary,
                cursor: &mut cursor,
                folder_removals: &mut folder_removals,
                folder_ancestry: &folder_ancestry,
            },
            completed,
        );
        next.pull_cursor = since;
        save_pull_checkpoint(root, &mut next)
    })
    .await;
    if let Err(kind) = downloaded {
        let stopped = StoppedStep {
            kind,
            summary,
            reached: next,
        };
        return ended_by_swap(root, state, stopped);
    }
    for change_seq in
        super::folders::apply_removals(&mut next, root, folder_removals, pre_write, &mut summary)
    {
        cursor.fail(change_seq);
    }
    append_derived_renames(&mut summary, &state.object_map, &next.object_map);
    next.max_version = cursor.value();
    next.pull_cursor = cursor.value();
    let checkpoint_saved = save_checkpoint(root, &mut next).is_ok();
    if !checkpoint_saved {
        record_checkpoint_failure(&mut summary);
    }
    if checkpoint_saved && !cursor.has_failures() {
        checkpoint::clear_ancestry(root);
    }
    Ok((summary, next))
}

pub(super) fn cap_cursor(highest: u64, lowest_failed: Option<u64>) -> u64 {
    lowest_failed
        .map(|failed| highest.min(failed.saturating_sub(1)))
        .unwrap_or(highest)
}
