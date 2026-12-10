//! The one compare-then-write workflow: a batch of changes applied under the store gate and the
//! vault mutation guard, each checked against the text the caller last saw.

use futo_notes_core::files::{vault_fs, vault_mutation_guard};
use futo_notes_model::split_id;

use crate::{note_filename, paths, LocalNoteStore, MutationResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardedChange {
    /// Install a new note at exactly `id`. Refused if `id` or a collision twin
    /// (case/NFC fold) exists. Missing parent folders are created.
    Create { id: String, content: String },
    /// Overwrite `id` only while its text is exactly `expected` and no editor is attached.
    Replace {
        id: String,
        expected: String,
        content: String,
    },
    /// Delete `id` only while its text is exactly `expected` and no editor is attached.
    Delete { id: String, expected: String },
    /// Rename/move `from` to exactly `to` (never suffixed). Refused if `from` is
    /// missing, if `to` or a collision twin of it is taken by another note, or if
    /// `expected` is Some and `from`'s text differs. Backlinks are rewritten as
    /// for `rename`.
    Rename {
        from: String,
        to: String,
        expected: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnRefusal {
    Stop,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum GuardedResult {
    /// `prior`: the note's text before the change (None for Create).
    /// `after`: the text at the final id after the change, read under the lock
    /// (None for Delete).
    Applied {
        mutation: MutationResult,
        prior: Option<String>,
        after: Option<String>,
    },
    /// A precondition did not hold; nothing was written for this change.
    Refused { reason: String },
    /// The change was attempted and the engine returned an error.
    Failed { reason: String },
    /// An earlier change was Refused/Failed under OnRefusal::Stop.
    NotAttempted,
}

impl LocalNoteStore {
    /// Apply `changes` in order as one workflow: the store gate and the vault
    /// mutation guard are held for the whole batch, and every precondition is
    /// checked under them. Err only when the gate cannot be taken.
    pub fn apply_guarded(
        &self,
        changes: &[GuardedChange],
        on_refusal: OnRefusal,
    ) -> Result<Vec<GuardedResult>, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        let mut results = Vec::with_capacity(changes.len());
        let mut stopped = false;
        for change in changes {
            if stopped {
                results.push(GuardedResult::NotAttempted);
                continue;
            }
            let result = self
                .apply_one_locked(change)
                .unwrap_or_else(|reason| GuardedResult::Failed { reason });
            if on_refusal == OnRefusal::Stop && !matches!(result, GuardedResult::Applied { .. }) {
                stopped = true;
            }
            results.push(result);
        }
        Ok(results)
    }

    /// The folder rule `create`/`move_note` apply ("" is the root), for
    /// validating a proposal before it is shown. Takes no lock.
    pub fn check_note_folder(&self, folder: &str) -> Result<(), String> {
        paths::validate_note_folder(&self.root, folder)
    }

    /// Whether `id` is free: no note at `id` or at a collision twin of it
    /// (case/NFC fold), ignoring `exclude`. The rule `Create`/`Rename` apply,
    /// for validating a proposal before it is shown. Takes no lock.
    pub fn note_id_free(&self, id: &str, exclude: Option<&str>) -> Result<bool, String> {
        Ok(crate::paths::unique_note_id(&self.root, id, exclude)? == id)
    }

    /// One change, under the gate and vault guard. `Err` is an engine error (`Failed`).
    fn apply_one_locked(&self, change: &GuardedChange) -> Result<GuardedResult, String> {
        let refuse = |reason: String| Ok(GuardedResult::Refused { reason });
        match change {
            GuardedChange::Create { id, content } => {
                let (folder, title) = split_id(id);
                if paths::unique_note_id(&self.root, id, None)? != *id {
                    let place = if folder.is_empty() {
                        "the top level".to_owned()
                    } else {
                        folder.clone()
                    };
                    return refuse(format!("a note named {title} already exists in {place}"));
                }
                if let Err(reason) = paths::validate_note_folder(&self.root, &folder) {
                    return refuse(reason);
                }
                let metadata = self.install_new(id, content, None)?;
                Ok(GuardedResult::Applied {
                    mutation: self.upsert_mutation(metadata),
                    prior: None,
                    after: Some(content.clone()),
                })
            }
            GuardedChange::Replace {
                id,
                expected,
                content,
            } => {
                let current = match self.read_existing(id)? {
                    None => return refuse(format!("{id} no longer exists")),
                    Some(current) if current != *expected => {
                        return refuse(format!("{id} changed since it was read"))
                    }
                    Some(current) => current,
                };
                if self.attached(id) {
                    return refuse(format!("{id} is open in the editor"));
                }
                // An error after the bytes landed (an unproven directory sync) still
                // changed the note: it is applied, with the error as a warning.
                let (metadata, warning) = match self.write_raw(id, content, None) {
                    Ok(metadata) => (metadata, None),
                    Err(reason) => match self.landed(id, content) {
                        Some(metadata) => (metadata, Some(reason)),
                        None => return Err(reason),
                    },
                };
                let mut mutation = self.upsert_mutation(metadata);
                mutation.warnings.extend(warning);
                Ok(GuardedResult::Applied {
                    mutation,
                    prior: Some(current),
                    after: Some(content.clone()),
                })
            }
            GuardedChange::Delete { id, expected } => {
                let current = match self.read_existing(id)? {
                    None => return refuse(format!("{id} no longer exists")),
                    Some(current) if current != *expected => {
                        return refuse(format!("{id} changed since it was read"))
                    }
                    Some(current) => current,
                };
                if self.attached(id) {
                    return refuse(format!("{id} is open in the editor"));
                }
                let mutation = self.delete_locked(id, |_| {
                    vault_fs::remove_local(&self.root, &note_filename(id)).map(|_| ())
                })?;
                Ok(GuardedResult::Applied {
                    mutation,
                    prior: Some(current),
                    after: None,
                })
            }
            GuardedChange::Rename { from, to, expected } => {
                let current = match self.read_existing(from)? {
                    None => return refuse(format!("{from} no longer exists")),
                    Some(current) => current,
                };
                if expected.as_ref().is_some_and(|text| *text != current) {
                    return refuse(format!("{from} changed since it was read"));
                }
                if paths::unique_note_id(&self.root, to, Some(from))? != *to {
                    return refuse(format!("{to} is taken"));
                }
                if let Err(reason) = paths::validate_note_folder(&self.root, &split_id(to).0) {
                    return refuse(reason);
                }
                let mutation = self.rename_raw(from, to)?;
                let final_id = mutation.final_id.clone().unwrap_or_else(|| to.clone());
                let after = self.read_existing(&final_id)?;
                Ok(GuardedResult::Applied {
                    mutation,
                    prior: Some(current),
                    after,
                })
            }
        }
    }

    /// An attached editor may hold a draft newer than the file; replacing or deleting the
    /// file would discard it. An unknown answer counts as attached.
    fn attached(&self, id: &str) -> bool {
        crate::editor_session::refuse_attached(&self.root, [id]).is_err()
    }

    /// The note's metadata when its text is exactly `content`.
    fn landed(&self, id: &str, content: &str) -> Option<crate::NoteMetadata> {
        let current = self.read_existing(id).ok().flatten()?;
        (current == content)
            .then(|| crate::vault::metadata(&self.root, id))
            .flatten()
    }
}
