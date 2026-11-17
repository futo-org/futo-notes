use std::path::Path;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::checkpoint::{self, ConnectedState};
use crate::journal::SyncRunJournal;
use crate::server::HttpClients;
use crate::sync::{self, PreWrite, Progress, SaveCheckpoint, SyncErrorKind, SyncSummary};

pub(super) async fn run(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    gate: &Arc<Mutex<()>>,
    root: &Path,
    progress: &Progress,
    pre_write: &PreWrite,
    run_journal: &SyncRunJournal,
    clients: &HttpClients,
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
) -> Result<SyncSummary, SyncErrorKind> {
    let _gate = gate.lock().await;
    let current = state
        .lock()
        .await
        .clone()
        .ok_or(SyncErrorKind::NotConnected)?;
    match sync::cycle_with_checkpoint_and_clients(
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
        Ok((summary, next)) => {
            *state.lock().await = Some(next);
            Ok(summary)
        }
        Err(failure) => {
            *state.lock().await = Some(failure.state);
            Err(with_purge_date(failure.kind, &current, clients).await)
        }
    }
}

/// A `403` says the account is pending deletion but not until when; the
/// account itself does, and stays readable throughout. Best-effort: a failed
/// read leaves the date unknown rather than the error unreported.
async fn with_purge_date(
    kind: SyncErrorKind,
    state: &ConnectedState,
    clients: &HttpClients,
) -> SyncErrorKind {
    if !matches!(
        kind,
        SyncErrorKind::AccountPendingDeletion { purge_at: None }
    ) {
        return kind;
    }
    let purge_at = match super::connect::client(clients, state) {
        Ok(http) => http.deletion_purge_at().await.ok().flatten(),
        Err(_) => None,
    };
    SyncErrorKind::AccountPendingDeletion { purge_at }
}

#[cfg(test)]
mod tests;
