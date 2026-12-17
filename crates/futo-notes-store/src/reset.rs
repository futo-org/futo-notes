//! `reset`: the destructive local reset, and what it may remove from a folder
//! the user chose.
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use futo_notes_core::files::app_files::{
    is_parked_backup_name, is_sync_claim_name, is_write_temp_name, LEGACY_SYNC_STATE_FILE,
    SYNC_ANCESTRY_FILE, SYNC_STATE_FILE, TXT_MIGRATION_SENTINEL,
};
use futo_notes_core::files::rename_journal::set_rename_scope_locked;
use futo_notes_core::files::{vault_fs, vault_mutation_guard};

use crate::{
    editor_session, note_filename, vault, welcome_seed, FileChange, LocalNoteStore, Reach,
};

/// Why a full reset failed. `Incomplete` is the one a person can act on: the
/// reset removed what it could and `notes_left` notes are still in the vault,
/// or `None` when a folder it left cannot be read, so no count is exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetError {
    /// The reset could not begin, so nothing was removed.
    Failed(String),
    /// The shell's owner guard refused the folder ([`crate::OwnerGuard`]): this
    /// build must not wipe it. Nothing was removed; the sentence says why.
    Refused(String),
    Incomplete {
        notes_left: Option<usize>,
        reason: String,
    },
}

impl fmt::Display for ResetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(reason) => write!(formatter, "full reset failed: {reason}"),
            Self::Refused(reason) => write!(formatter, "full reset refused: {reason}"),
            Self::Incomplete { reason, .. } => write!(formatter, "full reset incomplete: {reason}"),
        }
    }
}

impl LocalNoteStore {
    /// Whether this build may reset the folder at the root, asked the way
    /// [`Self::reset`] asks it, writing nothing. The shell asks it before any
    /// reset step that changes state (pausing and disconnecting sync, dropping
    /// its password): a refused reset must leave all of that as it was. An
    /// adopted reset removes only what the note walk reaches; the full-vault one
    /// clears every entry, dot-folders included, so its check reads them too.
    pub fn check_reset(&self) -> Result<(), ResetError> {
        self.require_owner(if self.adopted {
            Reach::Visible
        } else {
            Reach::Everything
        })
        .map_err(ResetError::Refused)
    }

    /// Destructive local reset. Session/sync shutdown ordering remains a shell
    /// responsibility; once called, this removes every vault entry, including
    /// images and hidden app-data, and reconciles search from the empty tree.
    /// Every editor attachment ends first, under the same gate hold, its draft
    /// discarded: no later save or close can write a note back (docs/rules.md M4).
    /// An adopted folder is the user's, shared with whatever else they keep
    /// there, so its reset removes only what FUTO Notes owns
    /// (`remove_owned_entries`). In a full-vault reset an entry that cannot be
    /// removed, at any depth, stops none of the others: search is rebuilt from
    /// what survived, then the reset fails as incomplete, counting the notes
    /// left. Nothing is rolled back (issue #32).
    pub fn reset(&self) -> Result<(), ResetError> {
        let _gate = self.lock_gate_any_root().map_err(ResetError::Failed)?;
        let _vault_mutation = vault_mutation_guard().map_err(ResetError::Failed)?;
        // Before anything is touched, ask whether this build may still wipe
        // what is at the root: the shell asked `check_reset` before it stopped
        // sync, and a folder at this path can have been swapped since.
        self.check_reset()?;
        self.ensure_root().map_err(ResetError::Failed)?;
        // A folder rename cut short parks the user's whole folder under
        // `.local-renames`. Finish or undo it first, so what is in it is back
        // in the vault, where the removals below take its notes and leave the
        // rest; a journal that cannot be settled stops the reset, with
        // nothing removed yet. A full-vault reset clears the folder wholesale.
        if self.adopted {
            self.recover_renames_locked().map_err(ResetError::Failed)?;
            set_rename_scope_locked(&self.root, None).map_err(ResetError::Failed)?;
        }
        let notes = vault::note_paths(&self.root);
        for (id, _) in &notes {
            editor_session::terminate_deleted(&self.root, id).map_err(ResetError::Failed)?;
        }
        let removals = notes
            .iter()
            .map(|(id, _)| FileChange::Removed(note_filename(id)))
            .collect::<Vec<_>>();
        self.before_write.before_write(&removals);
        let cleared = if self.adopted {
            remove_owned_entries(&self.root, notes.into_iter().map(|(_, path)| path))
        } else {
            vault_fs::clear(&self.root)
        };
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

fn remove_owned_entries(root: &Path, notes: impl Iterator<Item = PathBuf>) -> Result<(), String> {
    // One entry that will not go (a read-only note, a locked file) must not leave
    // the removable ones, or the sync checkpoints, behind: remove everything that
    // can be removed, then say what could not.
    let mut failures = Vec::new();
    let mut removed = notes.collect::<Vec<_>>();
    let mut gather = |listed: Result<Vec<PathBuf>, String>| match listed {
        Ok(paths) => removed.extend(paths),
        Err(reason) => failures.push(reason),
    };
    gather(files_named(root, |name| {
        is_sync_claim_name(name)
            || is_write_temp_name(name)
            || is_parked_backup_name(name)
            || matches!(
                name,
                SYNC_STATE_FILE
                    | LEGACY_SYNC_STATE_FILE
                    | SYNC_ANCESTRY_FILE
                    | TXT_MIGRATION_SENTINEL
            )
    }));
    for folder in vault::folders(root) {
        gather(files_named(&root.join(folder), |name| {
            is_write_temp_name(name) || is_parked_backup_name(name)
        }));
    }
    for path in &removed {
        if let Some(relative) = vault_fs::relative_name(root, path) {
            if let Err(reason) = vault_fs::remove(root, &relative) {
                failures.push(reason);
            }
        }
    }
    // Folders the removed notes leave empty stay: folders live until deleted,
    // and in a chosen folder they are the user's too.
    match failures.as_slice() {
        [] => Ok(()),
        [only] => Err(only.clone()),
        [first, ..] => Err(format!(
            "{first} ({} more could not be removed)",
            failures.len() - 1
        )),
    }
}

fn files_named(folder: &Path, matches: impl Fn(&str) -> bool) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("reset: list folder {}: {error}", folder.display())),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("reset: read entry in {}: {error}", folder.display()))?;
        if entry.file_name().to_str().is_some_and(&matches)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            paths.push(entry.path());
        }
    }
    Ok(paths)
}
