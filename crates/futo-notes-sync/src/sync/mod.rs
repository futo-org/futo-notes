use std::collections::HashSet;
use std::path::Path;

use crate::checkpoint::{self, ConnectedState, FolderCheckpoint};

mod chunking;
mod collision_resolution;
mod conflict_resolution;
mod encrypted_note;
mod ended_by_swap;
mod folders;
mod object_map;
mod outcome;
mod pull;
mod push;
#[cfg(test)]
mod test_support;
mod tombstones;
mod transfer;
mod transfer_retry;
mod vault;
mod vault_fs;

use crate::journal::{elapsed_ms, PhaseTimings, SyncRunJournal};
use crate::server::HttpClients;
use crate::session::connect;
pub(crate) use outcome::combine;
pub(super) use outcome::SyncPhase;
pub(crate) use outcome::{decision, ReconcileDecision};
pub use outcome::{
    ConnectInfo, FailureKind, PreWrite, Progress, RenamePair, SyncErrorKind, SyncFailure,
    SyncProgress, SyncSummary, WriteRefusal,
};
pub(crate) use pull::pull;
pub(crate) use push::push;
/// A shell's veto over a vault folder, asked before any cycle, connect or
/// disconnect reads or writes it: `Err` carries the sentence to show. The engine
/// holds a folder for as long as a live task runs, so a folder that changed hands
/// since the shell last resolved it must be caught here, not only by the shell.
pub type RootGuard = dyn Fn(&Path) -> Result<(), String> + Send + Sync;

pub(crate) type SaveCheckpoint =
    dyn Fn(&Path, &mut ConnectedState) -> Result<(), String> + Send + Sync;

pub(crate) struct CycleFailure {
    pub(crate) kind: SyncErrorKind,
    pub(crate) state: ConnectedState,
}

pub(crate) async fn cycle(
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    run_journal: &SyncRunJournal,
) -> Result<(SyncSummary, ConnectedState), SyncErrorKind> {
    let clients = HttpClients::new().map_err(connect::http_error)?;
    cycle_with_checkpoint_and_clients(
        state,
        root,
        progress,
        pre_write,
        &checkpoint::save,
        run_journal,
        &clients,
    )
    .await
    .map_err(|failure| failure.kind)
}

/// The visible push-first sequence: an optional bootstrap pull, then the push
/// (minus unmapped byte-identical copies of mapped notes, held back so a peer's
/// rename onto them can arrive first), then the pull from the cursor captured
/// *before* the push, then a second push of the held-back copies the pull left
/// unclaimed. The journal wraps this without participating in it — every
/// measurement is taken around a call whose arguments and ordering are
/// unchanged.
#[cfg(test)]
pub(crate) async fn cycle_with_checkpoint(
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    run_journal: &SyncRunJournal,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    let clients = HttpClients::new().map_err(|error| CycleFailure {
        kind: connect::http_error(error),
        state: state.clone(),
    })?;
    cycle_with_checkpoint_and_clients(
        state,
        root,
        progress,
        pre_write,
        save_checkpoint,
        run_journal,
        &clients,
    )
    .await
}

pub(crate) async fn cycle_with_checkpoint_and_clients(
    state: &ConnectedState,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    save_checkpoint: &SaveCheckpoint,
    run_journal: &SyncRunJournal,
    clients: &HttpClients,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    let cycle_started = std::time::Instant::now();
    let mut phases = PhaseTimings::default();
    let abandon = |kind: SyncErrorKind, reached: &ConnectedState, phases: PhaseTimings| {
        run_journal.record(
            state,
            reached,
            PhaseTimings {
                total_ms: elapsed_ms(cycle_started),
                ..phases
            },
            Err(&kind),
        );
        CycleFailure {
            kind,
            state: reached.clone(),
        }
    };
    let http = connect::client(clients, state).map_err(|kind| abandon(kind, state, phases))?;
    http.begin_cycle();
    // A refusal about the account that a step's requests met (pending
    // deletion, a revoked sign-in) outranks whatever that step ended with.
    let stop = || http.take_account_stop().map(SyncErrorKind::from);
    let fail = |kind: SyncErrorKind, reached: &ConnectedState, phases: PhaseTimings| {
        abandon(stop().unwrap_or(kind), reached, phases)
    };

    #[allow(clippy::result_large_err)]
    let finish = |summary: SyncSummary, reached: ConnectedState, phases: PhaseTimings| {
        if let Some(kind) = stop() {
            return Err(abandon(kind, &reached, phases));
        }
        // A save that met a vanished folder is only a summary failure; the
        // cycle still fails as the missing folder the session reports.
        if let Err(kind) = is_swapped(root, &reached) {
            return Err(abandon(kind, &reached, phases));
        }
        let phases = PhaseTimings {
            total_ms: elapsed_ms(cycle_started),
            ..phases
        };
        run_journal.record(state, &reached, phases, Ok(&summary));
        Ok((summary, reached))
    };

    // A vanished vault is never replaced by an empty directory (the desktop's
    // `resolve_root` rule), and without one every apply fails as something
    // else (github#44 read "3 notes couldn't be downloaded"): stop before the
    // first write and name the folder. A checkpoint that cannot be read or is
    // not the map's stops too: the map in memory may not be this folder's.
    if let Err(kind) = checkpoint::require_folder_checkpoint(root, state) {
        return Err(fail(kind, state, phases));
    }

    let (bootstrap, ready) = if needs_bootstrap(state) {
        let started = std::time::Instant::now();
        let bootstrapped = pull::pull_with_checkpoint_client(
            &http,
            state,
            root,
            0,
            progress,
            pre_write,
            save_checkpoint,
        )
        .await;
        phases.bootstrap_ms = elapsed_ms(started);
        match bootstrapped {
            // The bootstrap read every object, folder records included.
            Ok((summary, mut ready)) => {
                ready.folders.adopted = true;
                (summary, ready)
            }
            Err(failure) => return Err(fail(failure.kind, &failure.state, phases)),
        }
    } else {
        (SyncSummary::default(), state.clone())
    };
    if is_swapped(root, &ready).map_err(|kind| fail(kind, &ready, phases))? {
        return finish(bootstrap, ready, phases);
    }
    let pull_since = ready.pull_cursor;
    let started = std::time::Instant::now();
    // A copy of a mapped note waits for the pull: the server may have renamed
    // that note onto it, and an upload first made a second object.
    let held_back = match vault::local_scan(root) {
        Ok(scan) => push::copies_of_mapped_notes(&ready, root, &scan.files),
        Err(_) => HashSet::new(),
    };
    let pushed = push::push_with_checkpoint_client(
        &http,
        &ready,
        root,
        progress,
        pre_write,
        save_checkpoint,
        &held_back,
    )
    .await;
    phases.push_ms = elapsed_ms(started);
    let (pushed, after_push) = match pushed {
        Ok(pushed) => pushed,
        Err(CycleFailure {
            kind,
            state: reached,
        }) => return Err(fail(kind, &reached, phases)),
    };
    let (pushed, after_push) =
        adopt_folder_records(&http, pushed, after_push, root, pre_write).await;

    if is_swapped(root, &after_push).map_err(|kind| fail(kind, &after_push, phases))? {
        return finish(combine(bootstrap, pushed), after_push, phases);
    }
    let mut protected_paths = dirty_mapped_paths(&after_push, root);
    protected_paths.extend(push::local_renames::pending_rename_paths(&after_push, root));
    let started = std::time::Instant::now();
    let pulled = pull::pull_with_checkpoint_protected_client(
        &http,
        &after_push,
        root,
        pull_since,
        progress,
        pre_write,
        save_checkpoint,
        &protected_paths,
    )
    .await;
    phases.pull_ms = elapsed_ms(started);
    let (pulled, after_pull) = match pulled {
        Ok(pulled) => pulled,
        Err(failure) => return Err(fail(failure.kind, &failure.state, phases)),
    };
    if let Some(kind) = stop() {
        return Err(abandon(kind, &after_pull, phases));
    }

    // The copies the pull left unclaimed are new notes after all.
    let (late, after_pull) = if held_back.is_empty() {
        (SyncSummary::default(), after_pull)
    } else {
        if is_swapped(root, &after_pull).map_err(|kind| fail(kind, &after_pull, phases))? {
            let summary = combine(bootstrap, combine(pushed, pulled));
            return finish(summary, after_pull, phases);
        }
        let started = std::time::Instant::now();
        let late = push::push_with_checkpoint_client(
            &http,
            &after_pull,
            root,
            progress,
            pre_write,
            save_checkpoint,
            &HashSet::new(),
        )
        .await;
        phases.push_ms += elapsed_ms(started);
        match late {
            Ok(late) => late,
            Err(CycleFailure {
                kind,
                state: reached,
            }) => return Err(fail(kind, &reached, phases)),
        }
    };

    let summary = combine(bootstrap, combine(combine(pushed, pulled), late));
    finish(summary, after_pull, phases)
}

/// A step that met a swapped folder reports it only as a refused save, and the
/// next step would act on the old map: the cycle ends with what it did, and the
/// session reloads and reruns.
fn is_swapped(root: &Path, reached: &ConnectedState) -> Result<bool, SyncErrorKind> {
    match checkpoint::compare_with_folder(root, reached) {
        FolderCheckpoint::Unchanged => Ok(false),
        FolderCheckpoint::Changed => Ok(true),
        FolderCheckpoint::Unreadable(error) => Err(checkpoint::vault_folder_error(root, error)),
    }
}

/// A vault that has not read the server's folder records yet — the first
/// cycle on a version with folder sync — reads them now, after the push so
/// push-first holds, and pushes its folders from the next cycle on. (A
/// bootstrap pull already read them.) A failed adoption is retried next cycle
/// and leaves folder push off until then; it never fails the cycle.
async fn adopt_folder_records(
    http: &crate::server::Http,
    pushed: SyncSummary,
    mut ready: ConnectedState,
    root: &Path,
    pre_write: &PreWrite,
) -> (SyncSummary, ConnectedState) {
    if ready.folders.adopted {
        return (pushed, ready);
    }
    let mut adopted = SyncSummary::default();
    // A failure leaves `adopted` false: what was learned is kept, folder push
    // stays off, and the next cycle adopts again.
    let _ = folders::adopt(http, &mut ready, root, pre_write, &mut adopted).await;
    (combine(pushed, adopted), ready)
}

fn dirty_mapped_paths(state: &ConnectedState, root: &Path) -> HashSet<String> {
    state
        .object_map
        .iter()
        .filter_map(|(name, entry)| {
            let expected = entry.hash.as_deref()?;
            let current = vault::content_hash(root, name);
            (current.as_deref() != Some(expected)).then(|| name.clone())
        })
        .collect()
}

fn needs_bootstrap(state: &ConnectedState) -> bool {
    state.object_map.is_empty() && state.pending_creates.is_empty() && state.max_version == 0
}

#[cfg(test)]
mod behavior_tests;
#[cfg(test)]
mod failure_boundary_tests;
#[cfg(test)]
mod local_rename_tests;
