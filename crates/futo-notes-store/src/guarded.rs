//! The one compare-then-write workflow: a batch of changes applied under the store gate and the
//! vault mutation guard, each checked against the text the caller last saw.

use futo_notes_core::files::{vault_fs, vault_mutation_guard};
use futo_notes_model::split_id;

use crate::batch_relinks::Rewritten;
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
    /// `expected` is Some and `from`'s text differs. With `relink`, backlinks are
    /// rewritten as for `rename`; without it no other note is touched.
    Rename {
        from: String,
        to: String,
        expected: Option<String>,
        relink: bool,
    },
}

/// A note a rename's backlink rewrite changed: its final id and its text either side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkedNote {
    pub id: String,
    pub before: String,
    pub after: String,
}

/// See `LocalNoteStore::read_consistent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsistentRead {
    pub ids: Vec<String>,
    pub texts: Vec<Result<Option<String>, String>>,
}

/// See `LocalNoteStore::apply_guarded_with`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedBatch {
    pub results: Vec<GuardedResult>,
    /// The progress callback's error, if it failed: the batch stopped there.
    pub checkpoint_failure: Option<String>,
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
    /// `relinked`: for a Rename, every other note whose backlinks it rewrote.
    Applied {
        mutation: MutationResult,
        prior: Option<String>,
        after: Option<String>,
        relinked: Vec<RelinkedNote>,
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
    /// checked under them. An `expected` text is the note's text before the batch:
    /// backlinks an earlier rename in the batch rewrote are carried into it.
    /// Err only when the gate cannot be taken.
    pub fn apply_guarded(
        &self,
        changes: &[GuardedChange],
        on_refusal: OnRefusal,
    ) -> Result<Vec<GuardedResult>, String> {
        self.apply_guarded_with(changes, on_refusal, &mut |_: &GuardedResult| Ok(()))
            .map(|batch| batch.results)
    }

    /// `apply_guarded`, calling `landed(result)` after each applied change with its result,
    /// still under the gate: the caller records progress there. It must not call into this
    /// store. Err from it stops the batch (the rest are not attempted) and is returned as
    /// `checkpoint_failure`, after the last change too.
    pub fn apply_guarded_with(
        &self,
        changes: &[GuardedChange],
        on_refusal: OnRefusal,
        landed: &mut dyn FnMut(&GuardedResult) -> Result<(), String>,
    ) -> Result<GuardedBatch, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        let mut results = Vec::with_capacity(changes.len());
        let mut stopped = false;
        let mut checkpoint_failure = None;
        let mut rewritten = Rewritten::default();
        for change in changes {
            if stopped {
                results.push(GuardedResult::NotAttempted);
                continue;
            }
            let result = match rewritten.carry(change) {
                Ok(change) => {
                    let result = self
                        .apply_one_locked(&change)
                        .unwrap_or_else(|reason| GuardedResult::Failed { reason });
                    rewritten.record(&change, &result);
                    result
                }
                Err(reason) => GuardedResult::Refused { reason },
            };
            if matches!(result, GuardedResult::Applied { .. }) {
                if let Err(reason) = landed(&result) {
                    checkpoint_failure = Some(reason);
                    stopped = true;
                }
            } else if on_refusal == OnRefusal::Stop {
                stopped = true;
            }
            results.push(result);
        }
        Ok(GuardedBatch {
            results,
            checkpoint_failure,
        })
    }

    /// Every note id, and the text of each of `ids` (Ok(None) when missing, Err when it
    /// cannot be read), all read under the store gate and the vault mutation guard so no
    /// writer in this process lands between them.
    pub fn read_consistent(&self, ids: &[String]) -> Result<ConsistentRead, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        let all = crate::vault::note_paths(&self.root)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let texts = ids.iter().map(|id| self.read_existing(id)).collect();
        Ok(ConsistentRead { ids: all, texts })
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
        match change {
            GuardedChange::Create { id, content } => self.create_guarded(id, content),
            GuardedChange::Replace {
                id,
                expected,
                content,
            } => self.replace_guarded(id, expected, content),
            GuardedChange::Delete { id, expected } => self.delete_guarded(id, expected),
            GuardedChange::Rename {
                from,
                to,
                expected,
                relink,
            } => self.rename_guarded(from, to, expected.as_deref(), *relink),
        }
    }

    fn create_guarded(&self, id: &str, content: &str) -> Result<GuardedResult, String> {
        let refuse = |reason: String| Ok(GuardedResult::Refused { reason });
        let (folder, title) = split_id(id);
        if paths::unique_note_id(&self.root, id, None)? != id {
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
        // Exactly `id` or nothing: a writer outside the store can take it after
        // the check, and an approved name is never swapped for a suffixed one.
        let (metadata, warning) = match engine(self.install_exact(id, content)) {
            Ok(Some(metadata)) => (metadata, None),
            Ok(None) => return refuse(format!("a note named {title} was created meanwhile")),
            Err(reason) => match self.landed(id, content) {
                Some(metadata) => (metadata, Some(reason)),
                None => return Err(reason),
            },
        };
        let mut mutation = self.upsert_mutation(metadata);
        mutation.warnings.extend(warning);
        Ok(GuardedResult::Applied {
            mutation,
            prior: None,
            after: Some(content.to_owned()),
            relinked: Vec::new(),
        })
    }

    fn replace_guarded(
        &self,
        id: &str,
        expected: &str,
        content: &str,
    ) -> Result<GuardedResult, String> {
        let refuse = |reason: String| Ok(GuardedResult::Refused { reason });
        let current = match self.read_exact(id)? {
            None => return refuse(format!("{id} no longer exists")),
            Some(current) if current != expected => {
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
            after: Some(content.to_owned()),
            relinked: Vec::new(),
        })
    }

    fn delete_guarded(&self, id: &str, expected: &str) -> Result<GuardedResult, String> {
        let refuse = |reason: String| Ok(GuardedResult::Refused { reason });
        let current = match self.read_exact(id)? {
            None => return refuse(format!("{id} no longer exists")),
            Some(current) if current != expected => {
                return refuse(format!("{id} changed since it was read"))
            }
            Some(current) => current,
        };
        if self.attached(id) {
            return refuse(format!("{id} is open in the editor"));
        }
        let deleted = engine(self.delete_locked(id, |_| {
            vault_fs::remove_local(&self.root, &note_filename(id)).map(|_| ())
        }));
        // An error after the unlink (an unproven directory sync, an editor
        // session that would not end) still removed the note.
        let mutation = match deleted {
            Ok(mutation) => mutation,
            Err(reason) if matches!(self.read_existing(id), Ok(None)) => self.finish_mutation(
                Vec::new(),
                MutationResult {
                    removed: vec![id.to_owned()],
                    warnings: vec![reason],
                    ..MutationResult::default()
                },
            ),
            Err(reason) => return Err(reason),
        };
        Ok(GuardedResult::Applied {
            mutation,
            prior: Some(current),
            after: None,
            relinked: Vec::new(),
        })
    }

    fn rename_guarded(
        &self,
        from: &str,
        to: &str,
        expected: Option<&str>,
        relink: bool,
    ) -> Result<GuardedResult, String> {
        let refuse = |reason: String| Ok(GuardedResult::Refused { reason });
        let current = match self.read_exact(from)? {
            None => return refuse(format!("{from} no longer exists")),
            Some(current) => current,
        };
        if expected.is_some_and(|text| text != current) {
            return refuse(format!("{from} changed since it was read"));
        }
        if paths::unique_note_id(&self.root, to, Some(from))? != to {
            return refuse(format!("{to} is taken"));
        }
        if let Err(reason) = paths::validate_note_folder(&self.root, &split_id(to).0) {
            return refuse(reason);
        }
        let mut own = None;
        let (mutation, relinked) = match engine(self.rename_raw_with(from, to, relink, &mut own)) {
            Ok(done) => done,
            // An error after the move (an unproven directory sync, a refused
            // stamp) still moved the note; its backlinks were not rewritten. Its
            // text may hold a rewritten link to itself, so presence is the proof:
            // `to` was free and `from` held, under the gate and vault guard.
            Err(reason)
                if matches!(self.read_existing(from), Ok(None))
                    && matches!(self.read_existing(to), Ok(Some(_))) =>
            {
                let upserted = crate::vault::metadata(&self.root, to).into_iter().collect();
                let mutation = self.finish_mutation(
                    upserted,
                    MutationResult {
                        removed: vec![from.to_owned()],
                        renamed: vec![crate::NoteRename {
                            from: from.to_owned(),
                            to: to.to_owned(),
                        }],
                        final_id: Some(to.to_owned()),
                        warnings: vec![reason],
                        ..MutationResult::default()
                    },
                );
                (mutation, Vec::new())
            }
            Err(reason) => return Err(reason),
        };
        // The text the move left: the source's, with its link to itself rewritten when the
        // planner rewrote it. Bytes a writer outside the store put there since are not the
        // rename's, so undo, which expects this text, refuses to restore over them.
        let written = own.unwrap_or_else(|| current.clone());
        let final_id = mutation.final_id.clone().unwrap_or_else(|| to.to_owned());
        let after = match self.read_existing(&final_id) {
            Ok(Some(now)) if now == current => now,
            _ => written,
        };
        Ok(GuardedResult::Applied {
            mutation,
            prior: Some(current),
            after: Some(after),
            relinked,
        })
    }

    /// The note stored under exactly `id`. On a case- or normalization-insensitive disk a
    /// read of `Draft` opens `draft`, a different note: that reads as missing.
    fn read_exact(&self, id: &str) -> Result<Option<String>, String> {
        let text = self.read_existing(id)?;
        if text.is_some()
            && !crate::vault::collision_candidates(&self.root, id)
                .iter()
                .any(|c| c == id)
        {
            return Ok(None);
        }
        Ok(text)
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

#[cfg(test)]
thread_local! {
    static FAIL_AFTER_LANDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The next engine call on this thread that succeeds reports an error instead, as an
/// unproven sync or a failed cleanup after the change landed would.
#[cfg(test)]
pub(crate) fn fail_after_landing() {
    FAIL_AFTER_LANDING.with(|fail| fail.set(true));
}

#[cfg(test)]
thread_local! {
    static AFTER_LANDING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// The next engine call on this thread that succeeds runs `write` right after, as a writer
/// outside the store landing just after the change would.
#[cfg(test)]
pub(crate) fn after_landing(write: Box<dyn FnOnce()>) {
    AFTER_LANDING.with(|hook| *hook.borrow_mut() = Some(write));
}

/// An engine call's result, passed through (tests can inject an error or an outside write
/// after landing).
fn engine<T>(result: Result<T, String>) -> Result<T, String> {
    #[cfg(test)]
    if result.is_ok() {
        if let Some(write) = AFTER_LANDING.with(|hook| hook.borrow_mut().take()) {
            write();
        }
        if FAIL_AFTER_LANDING.with(|fail| fail.replace(false)) {
            return Err("injected failure after landing".to_owned());
        }
    }
    result
}
