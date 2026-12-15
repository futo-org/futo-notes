//! Full reset: remove every vault entry, then rebuild search from what is left.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::PoisonError;

use futo_notes_core::files::{vault_fs, vault_mutation_guard};

use crate::{
    editor_session, io_error, note_filename, vault, welcome_seed, FileChange, LocalNoteStore,
};

/// Why a full reset failed. `Incomplete` is the one a person can act on: the
/// reset removed what it could and `notes_left` notes are still in the vault,
/// or `None` when a folder it left cannot be read, so no count is exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetError {
    /// The reset could not begin, so nothing was removed.
    Failed(String),
    Incomplete {
        notes_left: Option<usize>,
        reason: String,
    },
}

impl fmt::Display for ResetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(reason) => write!(formatter, "full reset failed: {reason}"),
            Self::Incomplete { reason, .. } => write!(formatter, "full reset incomplete: {reason}"),
        }
    }
}

impl LocalNoteStore {
    /// Destructive local reset. Session/sync shutdown ordering remains a shell
    /// responsibility; once called, this removes every vault entry, including
    /// images and hidden app-data, and reconciles search from the empty tree.
    /// Every editor attachment ends first, under the same gate hold, its draft
    /// discarded: no later save or close can write a note back (docs/rules.md M4).
    /// An entry that cannot be removed, at any depth, stops none of the others:
    /// search is rebuilt from what survived, then the reset fails as
    /// incomplete, counting the notes left. Nothing is rolled back (issue #32).
    pub fn reset(&self) -> Result<(), ResetError> {
        let _gate = self.lock_gate().map_err(ResetError::Failed)?;
        let _vault_mutation = vault_mutation_guard().map_err(ResetError::Failed)?;
        fs::create_dir_all(&self.root)
            .map_err(io_error)
            .map_err(ResetError::Failed)?;
        let ids = vault::note_paths(&self.root)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        for id in &ids {
            editor_session::terminate_deleted(&self.root, id).map_err(ResetError::Failed)?;
        }
        let removals = ids
            .iter()
            .map(|id| FileChange::Removed(note_filename(id)))
            .collect::<Vec<_>>();
        self.before_write.before_write(&removals);
        let cleared = vault_fs::clear(&self.root);
        // A reset app is a fresh install: the next launch shows Welcome once
        // more. Best effort - a stuck marker only withholds the greeting.
        if let Some(index_dir) = self
            .app_data_index
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
        {
            let _ = welcome_seed::mark_reseed(index_dir);
        }
        self.rebuild_search();
        cleared.map_err(|reason| ResetError::Incomplete {
            notes_left: every_folder_readable(&self.root)
                .then(|| vault::note_paths(&self.root).len()),
            reason,
        })
    }
}

/// Whether every visible folder under `folder` lists: the note walk passes
/// over one that does not, or an entry whose type it cannot read, and the
/// notes there would go uncounted.
fn every_folder_readable(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries.into_iter().all(|entry| {
        let Ok(entry) = entry else {
            return false;
        };
        if entry.file_name().to_string_lossy().starts_with('.') {
            return true;
        }
        match entry.file_type() {
            Ok(kind) => !kind.is_dir() || every_folder_readable(&entry.path()),
            Err(_) => false,
        }
    })
}
