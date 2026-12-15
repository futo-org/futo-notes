use std::path::Path;

use crate::checkpoint::{self, ConnectedState, FolderCheckpoint};

use super::outcome::append_derived_renames;
use super::{CycleFailure, SyncErrorKind, SyncSummary};

pub(super) struct StoppedStep {
    pub(super) kind: SyncErrorKind,
    pub(super) summary: SyncSummary,
    pub(super) reached: ConnectedState,
}

/// A push or pull step stopped by a swapped folder (a refused save or the
/// remote-delete guard: an I/O or missing-folder error) ends with what it did, so the
/// session's rerun still reports those notes; the session's reload records the
/// swap. Any other stop, such as an account refusal met meanwhile, is the
/// step's failure.
#[allow(clippy::result_large_err)]
pub(super) fn ended_by_swap(
    root: &Path,
    before: &ConnectedState,
    stopped: StoppedStep,
) -> Result<(SyncSummary, ConnectedState), CycleFailure> {
    let StoppedStep {
        kind,
        mut summary,
        reached,
    } = stopped;
    let swapped = matches!(kind, SyncErrorKind::Io(_) | SyncErrorKind::VaultMissing(_))
        && checkpoint::compare_with_folder(root, &reached) == FolderCheckpoint::Changed;
    if !swapped {
        return Err(CycleFailure {
            kind,
            state: reached,
        });
    }
    append_derived_renames(&mut summary, &before.object_map, &reached.object_map);
    Ok((summary, reached))
}

#[cfg(test)]
mod tests;
