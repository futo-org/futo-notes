use std::path::Path;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::checkpoint::{
    self, compare_with_folder, vault_folder_error, ConnectedState, FolderCheckpoint,
    VAULT_CHANGED_DURING_SYNC,
};
use crate::journal::SyncRunJournal;
use crate::server::HttpClients;
use crate::sync::combine;
use crate::sync::{
    self, PreWrite, Progress, RootGuard, SaveCheckpoint, SyncErrorKind, SyncSummary,
};

/// Asks the shell's guard about `root`, off the async threads (it reads the
/// folder's marks). No guard, no veto.
pub(super) async fn check_root(
    guard: Option<&Arc<RootGuard>>,
    root: &Path,
) -> Result<(), SyncErrorKind> {
    let Some(guard) = guard else {
        return Ok(());
    };
    let (guard, root) = (Arc::clone(guard), root.to_owned());
    tokio::task::spawn_blocking(move || guard(&root))
        .await
        .map_err(|error| SyncErrorKind::Io(error.to_string()))?
        .map_err(SyncErrorKind::FolderRefused)
}

pub(super) async fn run(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    gate: &Arc<Mutex<()>>,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    run_journal: &SyncRunJournal,
    clients: &HttpClients,
    root_guard: Option<&Arc<RootGuard>>,
) -> Result<SyncSummary, SyncErrorKind> {
    run_with_checkpoint_and_clients(
        state,
        gate,
        root,
        progress,
        pre_write,
        &checkpoint::save,
        run_journal,
        clients,
        root_guard,
    )
    .await
}

#[cfg(test)]
async fn run_with_checkpoint(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    gate: &Arc<Mutex<()>>,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    run_journal: &SyncRunJournal,
) -> Result<SyncSummary, SyncErrorKind> {
    let clients = HttpClients::new().map_err(super::connect::http_error)?;
    run_with_checkpoint_and_clients(
        state,
        gate,
        root,
        progress,
        pre_write,
        save_checkpoint,
        run_journal,
        &clients,
        None,
    )
    .await
}

async fn run_with_checkpoint_and_clients(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    gate: &Arc<Mutex<()>>,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    run_journal: &SyncRunJournal,
    clients: &HttpClients,
    root_guard: Option<&Arc<RootGuard>>,
) -> Result<SyncSummary, SyncErrorKind> {
    let _gate = gate.lock().await;
    let mut rerun_after: Option<SyncSummary> = None;
    let mut may_rerun = true;
    loop {
        // Before anything reads the folder or the held checkpoint is matched to
        // it, and again for a rerun after a swap: the folder at `root` is
        // whatever is there now, not what the shell approved when it started.
        check_root(root_guard, root).await?;
        let held = state
            .lock()
            .await
            .clone()
            .ok_or(SyncErrorKind::NotConnected)?;
        let current = matched_to_folder(held, root, run_journal);
        let (outcome, next) = match sync::cycle_with_checkpoint_and_clients(
            &current,
            root,
            progress,
            pre_write,
            save_checkpoint,
            run_journal,
            clients,
        )
        .await
        {
            Ok((summary, next)) => (Ok(summary), next),
            Err(failure) => (Err(failure.kind), failure.state),
        };
        // A swap met mid-cycle surfaces as whatever step met it first — a
        // refused save, often only a summary failure — so it is read from the
        // folder, not from the outcome.
        let folder = compare_with_folder(root, &next);
        *state.lock().await = Some(as_saved_in_folder(
            next,
            current,
            root,
            &folder,
            run_journal,
        ));
        match folder {
            FolderCheckpoint::Unchanged => {
                return outcome.map(|summary| match rerun_after.take() {
                    Some(first) => combine(first, summary),
                    None => summary,
                })
            }
            // A swap or a lost folder stops a step with an I/O or
            // missing-folder error; any other error (an account refusal, the
            // server) is the attempt's own, and stands.
            _ if outcome.as_ref().is_err_and(|kind| !is_folder_error(kind)) => return outcome,
            FolderCheckpoint::Unreadable(error) => return Err(vault_folder_error(root, error)),
            FolderCheckpoint::Changed if !may_rerun => {
                return Err(SyncErrorKind::Io(VAULT_CHANGED_DURING_SYNC.to_owned()))
            }
            FolderCheckpoint::Changed => may_rerun = false,
        }
        // What the swapped attempt already did (a peer's delete applied, a
        // download written) still reaches the app, counts included, since the
        // shells reconcile on them. Its failures are the swap's; the rerun
        // reports its own.
        rerun_after = outcome.ok().map(|first| SyncSummary {
            failures: Vec::new(),
            ..first
        });
    }
}

fn is_folder_error(kind: &SyncErrorKind) -> bool {
    matches!(kind, SyncErrorKind::Io(_) | SyncErrorKind::VaultMissing(_))
}

/// Memory is only a cache of the folder's checkpoint. Progress a save failed
/// to keep is dropped, as a relaunch would: a backup restored with that
/// checkpoint would pass every check, and the unsaved progress would read its
/// missing notes as deletes and its older text as edits. While the folder is
/// gone or unreadable it cannot be reloaded, so the state the cycle started
/// from, which matched it, is kept instead.
fn as_saved_in_folder(
    state: ConnectedState,
    before: ConnectedState,
    root: &Path,
    folder: &FolderCheckpoint,
    run_journal: &SyncRunJournal,
) -> ConnectedState {
    if checkpoint::is_saved(&state) {
        return state;
    }
    if matches!(folder, FolderCheckpoint::Unreadable(_)) {
        return before;
    }
    reloaded_from_folder(state, root, run_journal)
}

/// A folder that is gone or unreadable keeps the state: it may come back
/// intact, and the cycle reports it.
fn matched_to_folder(
    state: ConnectedState,
    root: &Path,
    run_journal: &SyncRunJournal,
) -> ConnectedState {
    if compare_with_folder(root, &state) != FolderCheckpoint::Changed {
        return state;
    }
    reloaded_from_folder(state, root, run_journal)
}

fn reloaded_from_folder(
    state: ConnectedState,
    root: &Path,
    run_journal: &SyncRunJournal,
) -> ConnectedState {
    let reloaded = super::connect::reload_folder_checkpoint(root, state.clone());
    // A checkpoint in an older layout never serializes back to its own bytes,
    // so a cycle that saved nothing reloads the same progress: no news.
    let same_progress = reloaded.checkpoint == state.checkpoint
        && reloaded.object_map == state.object_map
        && reloaded.pending_creates == state.pending_creates
        && reloaded.max_version == state.max_version
        && reloaded.pull_cursor == state.pull_cursor;
    if !same_progress {
        run_journal.record_checkpoint_reload(&state, &reloaded);
    }
    reloaded
}

#[cfg(test)]
mod tests;
