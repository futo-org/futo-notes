use std::collections::HashSet;
use std::path::Path;

use crate::checkpoint::{self, ConnectedState};

mod chunking;
mod collision_resolution;
mod conflict_resolution;
mod encrypted_note;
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
use outcome::combine;
pub(super) use outcome::SyncPhase;
pub(crate) use outcome::{decision, ReconcileDecision};
pub use outcome::{
    ConnectInfo, FailureKind, PreWrite, Progress, RenamePair, SyncErrorKind, SyncFailure,
    SyncProgress, SyncSummary, WriteRefusal,
};
pub(crate) use pull::pull;
pub(crate) use push::push;
pub(crate) type SaveCheckpoint = dyn Fn(&Path, &ConnectedState) -> Result<(), String> + Send + Sync;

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

    // The vault folder has to be there before anything in the cycle touches
    // disk. github#44: it was not, every apply failed, the user was told "3
    // notes couldn't be downloaded (will retry)" and audited a healthy server —
    // and then `checkpoint::save` recreated the folder behind him as a side
    // effect of `write_atomic_text`'s `create_dir_all`, leaving a stub holding
    // nothing but `.e2ee-state.json`. The desktop's own rule is that a vanished
    // vault is never replaced by an empty directory (`vault_location.rs`
    // `resolve_root`, guarded by "a vanished custom vault must never be
    // replaced by an empty directory"), so the engine must not do it either:
    // stop before the first write and say which folder and where to fix it.
    if !root.is_dir() {
        return Err(abandon(
            SyncErrorKind::VaultMissing(root.display().to_string()),
            state,
            phases,
        ));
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
            Ok(bootstrapped) => bootstrapped,
            Err(kind) => return Err(abandon(kind, state, phases)),
        }
    } else {
        (SyncSummary::default(), state.clone())
    };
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
        }) => return Err(abandon(kind, &reached, phases)),
    };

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
    // A refusal about the account that the pull's downloads met (pending
    // deletion, a revoked sign-in) ends the cycle as that error — with the
    // state the pull reached, which its checkpoint already holds on disk.
    let stop = || http.take_account_stop().map(SyncErrorKind::from);
    let (pulled, after_pull) = match pulled {
        Ok(pulled) => pulled,
        Err(kind) => return Err(abandon(stop().unwrap_or(kind), &after_push, phases)),
    };
    if let Some(kind) = stop() {
        return Err(abandon(kind, &after_pull, phases));
    }

    // The copies the pull left unclaimed are new notes after all.
    let (late, after_pull) = if held_back.is_empty() {
        (SyncSummary::default(), after_pull)
    } else {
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
            }) => return Err(abandon(kind, &reached, phases)),
        }
    };

    phases.total_ms = elapsed_ms(cycle_started);
    let summary = combine(bootstrap, combine(combine(pushed, pulled), late));
    run_journal.record(state, &after_pull, phases, Ok(&summary));
    Ok((summary, after_pull))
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
