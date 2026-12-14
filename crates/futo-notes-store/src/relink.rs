//! Identity changes: moving note files with rollback and rewriting the backlinks that point at them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use futo_notes_core::files::vault_fs::WriteError;
use futo_notes_core::files::{file_mtime_ms, vault_fs};
use futo_notes_model::{find_wikilinks, link_targets_naming, rewrite_wikilinks, split_id};

use crate::{
    note_filename, paths, rename_journal, vault, FileChange, LocalNoteStore, MutationResult,
    NoteRename, RelinkedNote,
};

impl LocalNoteStore {
    pub(crate) fn rename_raw(
        &self,
        old_id: &str,
        wanted_id: &str,
    ) -> Result<MutationResult, String> {
        self.rename_raw_with(old_id, wanted_id, true, &mut None)
            .map(|(mutation, _)| mutation)
    }

    /// `rename_raw`, with the backlink rewrite optional, and each note it
    /// rewrote with its text either side. `own` is set, once the rewrite is
    /// planned and before anything moves, to the moved note's own text with
    /// its link to itself rewritten, when it has one.
    pub(crate) fn rename_raw_with(
        &self,
        old_id: &str,
        wanted_id: &str,
        relink: bool,
        own: &mut Option<String>,
    ) -> Result<(MutationResult, Vec<RelinkedNote>), String> {
        if old_id == wanted_id {
            let upserted = vault::metadata(&self.root, old_id).into_iter().collect();
            let mutation = self.finish_mutation(
                upserted,
                MutationResult {
                    final_id: Some(old_id.to_owned()),
                    ..MutationResult::default()
                },
            );
            return Ok((mutation, Vec::new()));
        }
        let source = paths::note_path(&self.root, old_id)?;
        if !source.is_file() {
            return Err("source note does not exist".to_owned());
        }
        let final_id = paths::unique_note_id(&self.root, wanted_id, Some(old_id))?;
        let mappings = vec![(old_id.to_owned(), final_id.clone())];
        let relinks = plan_relinks(&self.root, &mappings, true, relink)?;
        own.clone_from(&relinks.rewritten.get(&final_id).cloned());
        let mut changes = rename_changes(&mappings);
        changes.extend(
            relinks
                .rewritten
                .keys()
                .map(|id| FileChange::Changed(note_filename(id))),
        );
        self.before_write.before_write(&changes);
        let moved = self.move_journaled(&mappings, None)?;
        // Folder moves also arrive here; only a title change counts as an edit.
        if split_id(old_id).1 != split_id(&final_id).1 {
            self.stamp_note(&final_id, None)?;
        }
        let texts = relinks.texts();
        let mut result = self.finish_mappings(mappings, relinks, Some(final_id.clone()));
        self.commit_journaled(moved, &mut result);
        // Only the rewrites that were written; the moved note's own text is the caller's.
        let relinked = texts
            .into_iter()
            .filter(|note| note.id != final_id && result.relinked.contains(&note.id))
            .collect();
        Ok((result, relinked))
    }

    /// Move notes (or one folder holding them) under the rename journal. The
    /// caller holds the gate and vault guard and has prepared its relinks;
    /// after `finish_mappings` it passes the result to `commit_journaled`.
    pub(crate) fn move_journaled(
        &self,
        mappings: &[(String, String)],
        folder: Option<(&str, &str)>,
    ) -> Result<rename_journal::JournaledMove, String> {
        // Leftovers of an earlier failure in this process come first, so the
        // journal never holds two transactions racing for one path.
        self.recover_renames_locked()?;
        rename_journal::move_journaled(&self.root, mappings, folder)
    }

    pub(crate) fn commit_journaled(
        &self,
        moved: rename_journal::JournaledMove,
        result: &mut MutationResult,
    ) {
        // The files already moved; the next recovery commits the record.
        if let Err(error) = rename_journal::commit(&self.root, moved) {
            result
                .warnings
                .push(format!("rename recorded for recovery: {error}"));
        }
    }

    /// Finish or undo interrupted journaled moves (vault guard held). Returns
    /// warnings. Recovery runs with no editor attached to the moved notes:
    /// after a crash there is none, and in-process leftovers are only ever a
    /// failed commit record, whose rewrite already ran.
    pub(crate) fn recover_renames_locked(&self) -> Result<Vec<String>, String> {
        let recovered = rename_journal::recover(&self.root)?;
        let mut warnings = recovered.warnings;
        for (id, mappings) in recovered.finished {
            let relinks = prepare_relinks_detached(&self.root, &mappings)?;
            warnings.extend(self.finish_mappings(mappings, relinks, None).warnings);
            rename_journal::commit_recovered(&self.root, id)?;
        }
        Ok(warnings)
    }

    pub(crate) fn finish_mappings(
        &self,
        mappings: Vec<(String, String)>,
        relinks: Relinks,
        final_id: Option<String>,
    ) -> MutationResult {
        let mut warnings = relinks
            .skipped
            .iter()
            .map(|id| format!("backlink rewrite skipped for {id}: the note is not valid UTF-8"))
            .collect::<Vec<_>>();
        let mut touched = HashSet::new();
        let mut relinked = Vec::new();
        for (id, content) in relinks.rewritten {
            match paths::note_path(&self.root, &id).and_then(|_| {
                #[cfg(test)]
                if FAIL_RELINK_WRITE.with(|fail| fail.borrow().as_deref() == Some(id.as_str())) {
                    return Err("injected relink write failure".to_owned());
                }
                // Best effort: a failed restore must not drop a note whose bytes
                // already changed from the mutation every shell renders from.
                let relative = note_filename(&id);
                let preserved = fs::metadata(self.root.join(&relative))
                    .ok()
                    .as_ref()
                    .map(file_mtime_ms);
                let written =
                    vault_fs::write_atomic_local(&self.root, &relative, content.as_bytes());
                // Installed bytes count as a rewrite even when their directory
                // fsync failed; that one is reported below as well.
                let durability = match written {
                    Ok(()) => None,
                    Err(WriteError::InstalledNotDurable(error)) => Some(error),
                    Err(error) => return Err(error.into()),
                };
                if let Some(previous) = preserved {
                    let _ = vault_fs::set_mtime_ms(&self.root, &relative, previous);
                }
                Ok(durability)
            }) {
                Ok(durability) => {
                    touched.insert(id.clone());
                    self.search.notify(&FileChange::Changed(note_filename(&id)));
                    relinked.push(id.clone());
                    if let Some(error) = durability {
                        warnings.push(format!("backlink rewrite for {id} is not durable: {error}"));
                    }
                }
                Err(error) => warnings.push(format!("backlink rewrite for {id}: {error}")),
            }
        }
        for transition in relinks.attachments {
            transition.finish();
        }
        relinked.sort();
        for (from, to) in &mappings {
            self.search.notify(&FileChange::Renamed {
                from: note_filename(from),
                to: note_filename(to),
            });
            touched.insert(to.clone());
        }
        let upserted = touched
            .into_iter()
            .filter_map(|id| vault::metadata(&self.root, &id))
            .collect::<Vec<_>>();
        self.finish_mutation(
            upserted,
            MutationResult {
                removed: mappings.iter().map(|(from, _)| from.clone()).collect(),
                renamed: mappings
                    .into_iter()
                    .map(|(from, to)| NoteRename { from, to })
                    .collect(),
                final_id,
                relinked,
                warnings,
                ..MutationResult::default()
            },
        )
    }
}

/// The backlink rewrite a rename plans before it moves anything.
#[derive(Default)]
pub(crate) struct Relinks {
    /// Rewritten bodies to write, keyed by the note's FINAL id.
    pub(crate) rewritten: HashMap<String, String>,
    /// Each rewritten note's body before the rewrite, by the same key.
    originals: HashMap<String, String>,
    /// Final ids of notes whose links matched but whose bytes are not UTF-8.
    /// They are left byte-for-byte untouched: re-encoding one would destroy
    /// every byte it could not decode, and writing the new link into a file of
    /// unknown encoding cannot promise the rest survives either.
    skipped: Vec<String>,
    attachments: Vec<crate::editor_session::IdentityTransition>,
}

impl Relinks {
    fn texts(&self) -> Vec<RelinkedNote> {
        let mut texts = self
            .rewritten
            .iter()
            .filter_map(|(id, after)| {
                Some(RelinkedNote {
                    id: id.clone(),
                    before: self.originals.get(id)?.clone(),
                    after: after.clone(),
                })
            })
            .collect::<Vec<_>>();
        texts.sort_by(|a, b| a.id.cmp(&b.id));
        texts
    }
}

pub(crate) fn prepare_relinks(
    root: &Path,
    mappings: &[(String, String)],
) -> Result<Relinks, String> {
    plan_relinks(root, mappings, true, true)
}

/// The same rewrite after the files already moved, for recovery: links still
/// naming a source resolve against the pre-move ids (`rewrite_wikilinks`
/// restores them), and notes already rewritten no longer name it.
fn prepare_relinks_detached(root: &Path, mappings: &[(String, String)]) -> Result<Relinks, String> {
    plan_relinks(root, mappings, false, true)
}

/// `relink` false plans no rewrite: only the moved notes' editor transitions.
fn plan_relinks(
    root: &Path,
    mappings: &[(String, String)],
    attached: bool,
    relink: bool,
) -> Result<Relinks, String> {
    if mappings.is_empty() {
        return Ok(Relinks::default());
    }
    if !relink {
        return Ok(Relinks {
            attachments: if attached {
                transitions(root, mappings, &Relinks::default())?
            } else {
                Vec::new()
            },
            ..Relinks::default()
        });
    }
    let raw = vault::bodies(root);
    // Every note counts toward link resolution, decodable or not.
    let mut ids = raw.keys().cloned().collect::<Vec<_>>();
    // An undecodable note gets a lossy view, used ONLY to learn whether the
    // rename would have rewritten it. It is never written.
    let notes = raw
        .into_iter()
        .map(|(id, bytes)| match String::from_utf8(bytes) {
            Ok(body) => (id, body, true),
            Err(error) => (
                id,
                String::from_utf8_lossy(error.as_bytes()).into_owned(),
                false,
            ),
        })
        .collect::<Vec<_>>();
    let mut bodies = notes
        .iter()
        .map(|(_, body, _)| body.clone())
        .collect::<Vec<_>>();

    // The mappings each link target could name.
    let mut naming = HashMap::<&str, Vec<usize>>::new();
    for (index, (old, _)) in mappings.iter().enumerate() {
        for target in link_targets_naming(old) {
            naming.entry(target).or_default().push(index);
        }
    }
    // Queue a note for each mapping from `first` on that one of its links could
    // name. A body is scanned once up front and again after each rewrite of it:
    // the mappings apply in order, and a later one may rewrite the new link.
    let queue = |queued: &mut [HashSet<usize>], note: usize, body: &str, first: usize| {
        for link in find_wikilinks(body) {
            for &index in naming.get(link.target.as_str()).into_iter().flatten() {
                if index >= first {
                    queued[index].insert(note);
                }
            }
        }
    };
    let mut queued = vec![HashSet::new(); mappings.len()];
    for (note, body) in bodies.iter().enumerate() {
        queue(&mut queued, note, body, 0);
    }
    // ponytail: each queued link still resolves against every id; index the ids
    // if moving most of a large vault at once gets slow.
    for (index, (old, new)) in mappings.iter().enumerate() {
        for note in std::mem::take(&mut queued[index]) {
            let (rewritten, count) = rewrite_wikilinks(&bodies[note], old, new, &ids);
            if count > 0 {
                queue(&mut queued, note, &rewritten, index + 1);
                bodies[note] = rewritten;
            }
        }
        if let Some(position) = ids.iter().position(|id| id == old) {
            ids[position] = new.clone();
        }
    }

    let final_ids = mappings.iter().cloned().collect::<HashMap<_, _>>();
    let mut relinks = Relinks::default();
    for ((old_id, original, decodable), body) in notes.into_iter().zip(bodies) {
        if body == original {
            continue;
        }
        let id = final_ids.get(&old_id).cloned().unwrap_or(old_id);
        if decodable {
            relinks.originals.insert(id.clone(), original);
            relinks.rewritten.insert(id, body);
        } else {
            relinks.skipped.push(id);
        }
    }
    relinks.skipped.sort();
    if attached {
        relinks.attachments = transitions(root, mappings, &relinks)?;
    }
    Ok(relinks)
}

/// The editor identity transitions for the moved notes and every rewritten one.
fn transitions(
    root: &Path,
    mappings: &[(String, String)],
    relinks: &Relinks,
) -> Result<Vec<crate::editor_session::IdentityTransition>, String> {
    let mut coordinated = mappings.to_vec();
    coordinated.extend(
        relinks
            .rewritten
            .keys()
            .filter(|id| !mappings.iter().any(|(_, to)| to == *id))
            .map(|id| (id.clone(), id.clone())),
    );
    coordinated.sort();
    Ok(coordinated
        .iter()
        .map(|(from, to)| {
            crate::editor_session::IdentityTransition::prepare(
                root,
                from,
                to,
                relinks.rewritten.get(to),
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect())
}

pub(crate) fn rename_changes(mappings: &[(String, String)]) -> Vec<FileChange> {
    mappings
        .iter()
        .map(|(from, to)| FileChange::Renamed {
            from: note_filename(from),
            to: note_filename(to),
        })
        .collect()
}

pub(crate) fn prune_empty_parents(root: &Path, note_path: &Path) {
    let Some(mut directory) = note_path.parent().map(Path::to_owned) else {
        return;
    };
    while directory != root && directory.starts_with(root) {
        let empty = fs::read_dir(&directory)
            .ok()
            .and_then(|mut entries| entries.next())
            .is_none();
        let removed = empty
            && vault_fs::relative_name(root, &directory)
                .is_some_and(|relative| vault_fs::remove_dir(root, &relative, false).is_ok());
        if !removed {
            return;
        }
        let Some(parent) = directory.parent() else {
            return;
        };
        directory = parent.to_owned();
    }
}

pub(crate) fn same_physical(left: &Path, right: &Path) -> bool {
    fs::canonicalize(left)
        .ok()
        .zip(fs::canonicalize(right).ok())
        .map(|(left, right)| left == right)
        .unwrap_or(false)
}

#[cfg(test)]
thread_local! {
    static FAIL_RELINK_WRITE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Backlink rewrites of note `id` on this thread fail, as a full disk would.
#[cfg(test)]
pub(crate) fn fail_relink_write(id: Option<&str>) {
    FAIL_RELINK_WRITE.with(|fail| *fail.borrow_mut() = id.map(str::to_owned));
}
