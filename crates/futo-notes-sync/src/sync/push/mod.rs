use std::collections::HashSet;
use std::path::Path;

use futo_notes_core::files::{
    classify_incoming_sync_path, IncomingSyncPath, IGNORE_UNPORTABLE_NAME,
};

use crate::checkpoint::{self, ConnectedState};
use crate::server::Http;
use crate::session::connect::client;

use super::ended_by_swap::{ended_by_swap, StoppedStep};
use super::outcome::decision;
use super::outcome::{append_derived_renames, record_checkpoint_failure, FailureKind, SyncFailure};
use super::tombstones::recover_stale_claims;
use super::vault::{local_scan, LocalFile};
use super::{
    CycleFailure, PreWrite, Progress, SaveCheckpoint, SyncErrorKind, SyncPhase, SyncProgress,
    SyncSummary,
};

mod delete_local;
pub(in crate::sync) mod local_changes;
pub(in crate::sync) mod local_renames;
#[cfg(test)]
pub(in crate::sync) mod scan_hook;
#[cfg(test)]
mod tests;

use super::transfer::upload_executor::{recover_pending_creates, upload_local_files, UploadFiles};
use delete_local::delete_missing_objects;
pub(in crate::sync) use local_changes::copies_of_mapped_notes;
use local_changes::{detect_local_renames, missing_local_files};
use local_renames::{acknowledge_uploaded, claim_local_renames};

pub(in crate::sync) mod reason {
    pub(in crate::sync) const NOT_ON_SERVER: &str = "not_on_server";
    pub(in crate::sync) const UNPORTABLE_NAME: &str = "unportable_local_name";
    pub(in crate::sync) const NAME_NOT_UTF8: &str = "local_name_not_utf8";
    pub(in crate::sync) const REJECTED_LOCAL_PATH: &str = "rejected_local_path";
    pub(in crate::sync) const REMOTE_OBJECT_DELETED: &str = "remote_object_was_deleted";
    pub(in crate::sync) const LOCAL_CONTENT_CHANGED: &str = "local_content_changed";
    pub(in crate::sync) const SERVER_REJECTED_413: &str = "server_rejected_413";
    pub(in crate::sync) const UNCHANGED_SINCE_413: &str = "unchanged_since_413";
    pub(in crate::sync) const LOCAL_FILE_GONE: &str = "local_file_gone";
    pub(in crate::sync) const SAME_HASH_AND_BASENAME: &str = "same_hash_and_basename";
    pub(in crate::sync) const LOCAL_RENAME_INTENT: &str = "local_rename_intent";
    pub(in crate::sync) const RENAME_TARGET_MAPPED: &str = "rename_target_still_mapped";
    pub(in crate::sync) const DELETE_LOST_TO_REMOTE_EDIT: &str = "delete_lost_to_remote_edit";
    pub(in crate::sync) const ENCRYPT_ERROR: &str = "encrypt_error";
    pub(in crate::sync) const READ_ERROR: &str = "read_error";
    pub(in crate::sync) const UPLOAD_ERROR: &str = "upload_error";
    pub(in crate::sync) const DELETE_ERROR: &str = "delete_error";
}

/// Drop the local files whose names no portable filesystem can hold, journaling
/// each one. Deliberately NOT a failure and never surfaced: the file stays on
/// disk untouched and simply does not take part in sync.
///
/// The portability question is asked with the same classifier the pull side
/// uses, plus one push-only rule: a name holding `\` (see the filter below).
/// Files the scan could not name at all (`unnamed`) are journaled here too.
fn uploadable_files(
    files: Vec<LocalFile>,
    unnamed: &[String],
    summary: &mut SyncSummary,
) -> Vec<LocalFile> {
    for name in unnamed {
        summary.decide(
            SyncPhase::Push,
            name,
            decision::IGNORED,
            reason::NAME_NOT_UTF8,
        );
    }
    files
        .into_iter()
        .filter(|file| match classify_incoming_sync_path(&file.name) {
            // A `\` inside a Unix name reads as a folder separator on Windows,
            // so a peer there would hold the note under another name. It is
            // unportable, never a rejected path, whatever the classifier makes
            // of the `\`.
            classified
                if file.name.contains('\\')
                    || matches!(
                        classified,
                        IncomingSyncPath::Ignore(why) if why == IGNORE_UNPORTABLE_NAME
                    ) =>
            {
                summary.decide(
                    SyncPhase::Push,
                    &file.name,
                    decision::IGNORED,
                    reason::UNPORTABLE_NAME,
                );
                false
            }
            IncomingSyncPath::Reject(why) => {
                summary.failures.push(SyncFailure {
                    filename: file.name.clone(),
                    kind: FailureKind::Rejected,
                    status_code: None,
                    detail: Some(why.into()),
                });
                summary.decide(
                    SyncPhase::Push,
                    &file.name,
                    decision::FAILED,
                    reason::REJECTED_LOCAL_PATH,
                );
                false
            }
            _ => true,
        })
        .collect()
}

pub(in crate::sync) fn status_detail(status: Option<u16>) -> String {
    status.map_or_else(|| "no status".to_owned(), |status| format!("HTTP {status}"))
}

pub(super) struct PushContext<'a> {
    pub(super) http: &'a Http,
    pub(super) state: &'a mut ConnectedState,
    pub(super) root: &'a Path,
    pub(super) summary: &'a mut SyncSummary,
    pub(super) pre_write: &'a PreWrite,
    pub(super) save_checkpoint: &'a SaveCheckpoint,
}

pub(crate) async fn push(
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
) -> Result<(SyncSummary, ConnectedState), SyncErrorKind> {
    push_with_checkpoint(state, root, progress, pre_write, &checkpoint::save)
        .await
        .map_err(|failure| failure.kind)
}

pub(crate) async fn push_with_checkpoint(
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    let clients = crate::server::HttpClients::new().map_err(|error| CycleFailure {
        kind: crate::session::connect::http_error(error),
        state: state.clone(),
    })?;
    let http = client(&clients, state).map_err(|kind| CycleFailure {
        kind,
        state: state.clone(),
    })?;
    push_with_checkpoint_client(
        &http,
        state,
        root,
        progress,
        pre_write,
        save_checkpoint,
        &HashSet::new(),
    )
    .await
}

/// A push, ended by any refusal about the account that its writes met
/// (pending deletion, no region, a revoked sign-in): that outranks whatever
/// the request that met it reported, and the pull does not run after it.
pub(super) async fn push_with_checkpoint_client(
    http: &Http,
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    held_back: &HashSet<String>,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    let pushed = push_files(
        http,
        state,
        root,
        progress,
        pre_write,
        save_checkpoint,
        held_back,
    )
    .await;
    let Some(stop) = http.take_account_stop() else {
        return pushed;
    };
    let reached = match pushed {
        Ok((_, reached)) | Err(CycleFailure { state: reached, .. }) => reached,
    };
    Err(CycleFailure {
        kind: stop.into(),
        state: reached,
    })
}

// The same `CycleFailure` every push entry point returns.
#[allow(clippy::result_large_err)]
async fn push_files(
    http: &Http,
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    held_back: &HashSet<String>,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    recover_stale_claims(root, pre_write);
    super::folders::recover_interrupted_respells(root, pre_write).map_err(|error| {
        CycleFailure {
            kind: SyncErrorKind::Io(error),
            state: state.clone(),
        }
    })?;
    #[cfg(test)]
    scan_hook::around("before");
    let scan = local_scan(root).map_err(|error| CycleFailure {
        kind: SyncErrorKind::Io(error),
        state: state.clone(),
    })?;
    #[cfg(test)]
    scan_hook::around("after");
    let mut files = scan.files;
    let local_folders = scan.folders;
    let mut next = state.clone();
    let mut summary = SyncSummary::default();
    let blocked_pending = recover_pending_creates(http, &mut next, root, &files, &mut summary)
        .await
        .map_err(|kind| CycleFailure {
            kind,
            state: next.clone(),
        })?;
    let claimed = claim_local_renames(&mut next, root, &files, &mut summary).map_err(|error| {
        CycleFailure {
            kind: SyncErrorKind::Io(error),
            state: next.clone(),
        }
    })?;
    let missing = missing_local_files(&next, &files);
    // A name a pending journaled rename holds is that move's, never a
    // candidate for the legacy basename-and-hash pairing.
    let unheld = missing
        .iter()
        .filter(|(name, _)| !claimed.held.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    let (mut claimed_missing, mut renamed_files) =
        detect_local_renames(&mut next, root, &files, &unheld, &mut summary).map_err(|error| {
            CycleFailure {
                kind: SyncErrorKind::Io(error),
                state: next.clone(),
            }
        })?;
    claimed_missing.extend(claimed.held.iter().cloned());
    renamed_files.extend(claimed.destinations.iter().cloned());
    files.sort_by_key(|file| file.size);

    // A name no portable filesystem can hold is never uploaded — but it MUST
    // stay in `files` above, because `missing_local_files` reads "in the object
    // map, absent from the local scan" as a local delete. Dropping it from the
    // scan would tombstone the note on the server and every peer. So the skip
    // happens here, on the upload list alone, after missing- and rename-
    // detection have already seen the file.
    let mut uploadable = uploadable_files(files, &scan.unnamed, &mut summary);
    // Held back until the cycle's pull has said whether the server moved a
    // note onto them (`copies_of_mapped_notes`); the cycle pushes them after.
    // A rename destination is never held: it is a PUT of an existing object,
    // so it cannot make the duplicate the hold prevents, and detection has
    // already rebound its map entry, so a late push would see it unchanged and
    // never send it.
    uploadable.retain(|file| !held_back.contains(&file.name) || renamed_files.contains(&file.name));

    progress(SyncProgress {
        phase: "pushing",
        current: 0,
        total: uploadable.len() + missing.len(),
    });
    let uploaded = upload_local_files(UploadFiles {
        context: PushContext {
            http,
            state: &mut next,
            root,
            summary: &mut summary,
            pre_write,
            save_checkpoint,
        },
        files: &uploadable,
        blocked_pending: &blocked_pending,
        renamed_files: &renamed_files,
        progress,
        progress_total: uploadable.len() + missing.len(),
    })
    .await;
    if let Err(kind) = uploaded {
        let stopped = StoppedStep {
            kind,
            summary,
            reached: next,
        };
        return ended_by_swap(root, state, stopped);
    }
    if let Err(kind) = delete_missing_objects(
        PushContext {
            http,
            state: &mut next,
            root,
            summary: &mut summary,
            pre_write,
            save_checkpoint,
        },
        missing,
        &claimed_missing,
    )
    .await
    {
        let stopped = StoppedStep {
            kind,
            summary,
            reached: next,
        };
        return ended_by_swap(root, state, stopped);
    }
    if let Err(kind) = super::folders::push_folders(
        &mut PushContext {
            http,
            state: &mut next,
            root,
            summary: &mut summary,
            pre_write,
            save_checkpoint,
        },
        &local_folders,
    )
    .await
    {
        let stopped = StoppedStep {
            kind,
            summary,
            reached: next,
        };
        return ended_by_swap(root, state, stopped);
    }
    append_derived_renames(&mut summary, &state.object_map, &next.object_map);
    if save_checkpoint(root, &mut next).is_err() {
        record_checkpoint_failure(&mut summary);
    } else if let Err(error) = acknowledge_uploaded(root, &claimed, &next) {
        // Kept intents replay against the same object next cycle.
        summary.failures.push(SyncFailure {
            filename: String::new(),
            kind: FailureKind::Checkpoint,
            status_code: None,
            detail: Some(error),
        });
    }
    Ok((summary, next))
}
