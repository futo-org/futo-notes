//! A same-named subfolder of a deleted folder moves up whole, under the first
//! free numbered name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use futo_notes_core::files::{collision_key, vault_fs};
use futo_notes_model::split_id;

use crate::{join_id, paths, vault, LocalNoteStore, MutationResult};

/// Subfolders of the deleted `folder` that hold files and would move up onto
/// its own path, back inside the tree being removed, each with the free
/// numbered name it moves up under instead. The volume's own check catches the
/// names its folding matches and `collision_key` does not (Linux case-folding
/// ignores some code points).
pub(super) fn numbered_twin_subfolders(
    root: &Path,
    folder: &str,
) -> Result<Vec<(String, String)>, String> {
    let target = paths::folder_path(root, folder)?;
    let parent = target.parent().ok_or("folder has no parent")?;
    let (parent_id, name) = split_id(folder);
    let subfolders = directory_names(&target)?;
    let mut twins = subfolders
        .iter()
        .filter(|subfolder| {
            (collision_key(subfolder) == collision_key(&name)
                || vault_fs::same_file(root, &join_id(&parent_id, subfolder), folder))
                && holds_files(&target.join(subfolder))
        })
        .cloned()
        .collect::<Vec<_>>();
    if twins.is_empty() {
        return Ok(Vec::new());
    }
    twins.sort();
    let mut taken_keys = directory_names(parent)?
        .iter()
        .chain(&subfolders)
        .map(|name| collision_key(name))
        .collect::<HashSet<_>>();
    let mut numbered_twins = Vec::with_capacity(twins.len());
    for twin in twins {
        let numbered = paths::first_free_variant(&twin, |candidate| {
            !taken_keys.contains(&collision_key(candidate))
                && fs::symlink_metadata(parent.join(candidate)).is_err()
                && fs::symlink_metadata(target.join(candidate)).is_err()
        });
        taken_keys.insert(collision_key(&numbered));
        paths::folder_path(root, &join_id(&parent_id, &numbered))
            .map_err(|error| format!("cannot number subfolder {twin}: {error}"))?;
        numbered_twins.push((twin, numbered));
    }
    Ok(numbered_twins)
}

/// A regular file, or an entry the walk cannot read.
fn holds_files(folder: &Path) -> bool {
    walkdir::WalkDir::new(folder)
        .into_iter()
        .any(|entry| entry.map_or(true, |entry| entry.file_type().is_file()))
}

fn directory_names(directory: &Path) -> Result<HashSet<String>, String> {
    let listing_failed =
        |error: std::io::Error| format!("folder listing failed: {}: {error}", directory.display());
    let mut names = HashSet::new();
    for entry in fs::read_dir(directory).map_err(listing_failed)? {
        let entry = entry.map_err(listing_failed)?;
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            names.insert(name);
        }
    }
    Ok(names)
}

impl LocalNoteStore {
    /// Each in one journaled folder rename, so its notes and files never part.
    /// After the other notes moved, so a failed move leaves every twin in place.
    pub(super) fn move_up_twin_subfolders(
        &self,
        folder: &str,
        twins: Vec<(String, String)>,
        twin_moves: &mut Vec<MutationResult>,
    ) -> Result<(), String> {
        let parent = split_id(folder).0;
        for (twin, numbered) in twins {
            self.recover_renames_locked()?;
            twin_moves
                .push(self.relocate_folder(&join_id(folder, &twin), &join_id(&parent, &numbered))?);
        }
        Ok(())
    }

    /// Ids a step relinked or upserted follow the renames of the steps after it.
    pub(super) fn merge_twin_moves(
        &self,
        delete: MutationResult,
        twin_moves: Vec<MutationResult>,
    ) -> MutationResult {
        if twin_moves.is_empty() {
            return delete;
        }
        let mut merged = MutationResult::default();
        let mut upserted_ids = BTreeSet::new();
        for step in [delete].into_iter().chain(twin_moves) {
            let renames = step
                .renamed
                .iter()
                .map(|rename| (rename.from.clone(), rename.to.clone()))
                .collect::<HashMap<_, _>>();
            let final_id = |id: String| renames.get(&id).cloned().unwrap_or(id);
            upserted_ids = upserted_ids.into_iter().map(final_id).collect();
            merged.relinked = merged.relinked.into_iter().map(final_id).collect();
            upserted_ids.extend(step.upserted.into_iter().map(|upserted| upserted.note.id));
            merged.removed.extend(step.removed);
            merged.renamed.extend(step.renamed);
            merged.relinked.extend(step.relinked);
            merged.warnings.extend(step.warnings);
        }
        merged.relinked.sort();
        merged.relinked.dedup();
        let notes = upserted_ids
            .iter()
            .filter_map(|id| vault::metadata(&self.root, id))
            .collect();
        self.finish_mutation(notes, merged)
    }
}
