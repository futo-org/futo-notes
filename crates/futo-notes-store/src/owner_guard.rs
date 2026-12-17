//! `OwnerGuard`: the shell's veto over a store's destructive boundaries.

use std::path::Path;
use std::sync::{Arc, PoisonError};

use crate::LocalNoteStore;
pub use futo_notes_core::files::folder_owner::Reach;

/// The shell's veto over the destructive boundaries of a store: a Full reset
/// and an editor attachment's save. It is asked about the vault root, and how
/// far to read from it ([`Reach`]), and answers `Err(sentence)` for a folder this
/// build must not write (a development build and a folder a production install
/// came to own since the shell last looked). The shell installs it with
/// [`LocalNoteStore::set_owner_guard`] when the build can be refused; a
/// production build installs none and is never refused. Like the sync engine's
/// `RootGuard`, it exists because the store holds its root for as long as the
/// app runs, and a folder at that path can be swapped.
pub type OwnerGuard = dyn Fn(&Path, Reach) -> Result<(), String> + Send + Sync;

impl LocalNoteStore {
    /// Has Full reset and every editor save ask `guard` about the root first
    /// (see [`OwnerGuard`]). Replaces any earlier guard.
    pub fn set_owner_guard(&self, guard: Arc<OwnerGuard>) {
        *self
            .owner_guard
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(guard);
    }

    /// The installed guard's answer for the root, read as far as `reach`;
    /// `Ok` when there is none. Asked with the gate held before a destructive
    /// write, and by `check_reset` before the shell starts a reset.
    pub(crate) fn require_owner(&self, reach: Reach) -> Result<(), String> {
        let guard = self
            .owner_guard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        guard.map_or(Ok(()), |guard| guard(&self.root, reach))
    }
}
