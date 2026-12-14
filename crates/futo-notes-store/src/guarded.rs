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

/// Notes this batch's renames relinked: by id now, the text before the batch and the text
/// now. A later change that expects a relinked note's text from before the batch expects the
/// relinked text instead, so renaming two notes where one links the other lands both.
#[derive(Default)]
struct Rewritten(std::collections::HashMap<String, (String, String)>);

impl Rewritten {
    /// `change` with an `expected` text carried through this batch's relinks.
    fn carry(&self, change: &GuardedChange) -> GuardedChange {
        let carried = |id: &str, expected: &str| match self.0.get(id) {
            Some((before, now)) if before == expected => now.clone(),
            _ => expected.to_owned(),
        };
        match change.clone() {
            GuardedChange::Replace {
                id,
                expected,
                content,
            } => GuardedChange::Replace {
                expected: carried(&id, &expected),
                id,
                content,
            },
            GuardedChange::Delete { id, expected } => GuardedChange::Delete {
                expected: carried(&id, &expected),
                id,
            },
            GuardedChange::Rename {
                from,
                to,
                expected,
                relink,
            } => GuardedChange::Rename {
                expected: expected.map(|text| carried(&from, &text)),
                from,
                to,
                relink,
            },
            create @ GuardedChange::Create { .. } => create,
        }
    }

    fn record(&mut self, change: &GuardedChange, result: &GuardedResult) {
        let GuardedResult::Applied {
            mutation, relinked, ..
        } = result
        else {
            return;
        };
        match change {
            GuardedChange::Rename { from, to, .. } => {
                // The note moved: what this batch did to it moves with it.
                if let Some(entry) = self.0.remove(from) {
                    let final_id = mutation.final_id.clone().unwrap_or_else(|| to.clone());
                    self.0.insert(final_id, entry);
                }
                for note in relinked {
                    let entry = self
                        .0
                        .entry(note.id.clone())
                        .or_insert_with(|| (note.before.clone(), note.before.clone()));
                    if entry.1 == note.before {
                        entry.1 = note.after.clone();
                    } else {
                        *entry = (note.before.clone(), note.after.clone());
                    }
                }
            }
            GuardedChange::Create { id, .. }
            | GuardedChange::Replace { id, .. }
            | GuardedChange::Delete { id, .. } => {
                self.0.remove(id);
            }
        }
    }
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
        self.apply_guarded_with(changes, on_refusal, &mut |_| Ok(()))
    }

    /// `apply_guarded`, calling `landed(n)` after each applied change, still under the
    /// gate, with `n` the number of changes applied so far: the caller records progress
    /// there. It must not call into this store. Err from it stops the batch: the next
    /// change is Failed with that reason and the rest are not attempted.
    pub fn apply_guarded_with(
        &self,
        changes: &[GuardedChange],
        on_refusal: OnRefusal,
        landed: &mut dyn FnMut(usize) -> Result<(), String>,
    ) -> Result<Vec<GuardedResult>, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        let mut results = Vec::with_capacity(changes.len());
        let mut stopped: Option<Option<String>> = None;
        let mut rewritten = Rewritten::default();
        let mut applied = 0;
        for change in changes {
            match stopped.as_mut() {
                Some(Some(reason)) => {
                    let reason = std::mem::take(reason);
                    results.push(GuardedResult::Failed { reason });
                    stopped = Some(None);
                    continue;
                }
                Some(None) => {
                    results.push(GuardedResult::NotAttempted);
                    continue;
                }
                None => {}
            }
            let change = rewritten.carry(change);
            let result = self
                .apply_one_locked(&change)
                .unwrap_or_else(|reason| GuardedResult::Failed { reason });
            rewritten.record(&change, &result);
            if matches!(result, GuardedResult::Applied { .. }) {
                applied += 1;
                if let Err(reason) = landed(applied) {
                    stopped = Some(Some(reason));
                }
            } else if on_refusal == OnRefusal::Stop {
                stopped = Some(None);
            }
            results.push(result);
        }
        Ok(results)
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
        let current = match self.read_existing(id)? {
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
        let current = match self.read_existing(id)? {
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
        let current = match self.read_existing(from)? {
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
        let (mutation, relinked) = match engine(self.rename_raw_with(from, to, relink)) {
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
        let final_id = mutation.final_id.clone().unwrap_or_else(|| to.to_owned());
        let after = self.read_existing(&final_id)?;
        Ok(GuardedResult::Applied {
            mutation,
            prior: Some(current),
            after,
            relinked,
        })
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

/// An engine call's result, passed through (tests can inject an error after landing).
fn engine<T>(result: Result<T, String>) -> Result<T, String> {
    #[cfg(test)]
    if result.is_ok() && FAIL_AFTER_LANDING.with(|fail| fail.replace(false)) {
        return Err("injected failure after landing".to_owned());
    }
    result
}
