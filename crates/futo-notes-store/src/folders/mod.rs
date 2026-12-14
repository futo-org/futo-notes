//! Folder workflows: create, rename, move, and delete a folder.

mod twin_subfolders;

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use futo_notes_core::files::{vault_fs, vault_mutation_guard};
use futo_notes_model::{make_id, split_id};

use crate::relink::{prepare_relinks, rename_changes};
use crate::{
    join_id, note_filename, paths, vault, vault_name, FileChange, LocalNoteStore, MutationResult,
};
use twin_subfolders::numbered_twin_subfolders;

fn sanitize_typed_folder_name(path: &str) -> String {
    let (parent, name) = split_id(path);
    make_id(&parent, &name)
}

fn validate_rebased_folders(
    root: &Path,
    folders: &BTreeSet<String>,
    from: &str,
    to: &str,
) -> Result<(), String> {
    for folder in folders
        .iter()
        .filter(|folder| *folder == from || folder.starts_with(&format!("{from}/")))
    {
        let rebased = if folder == from {
            to.to_owned()
        } else {
            format!("{to}/{}", &folder[from.len() + 1..])
        };
        paths::folder_path(root, &rebased)?;
    }
    Ok(())
}

impl LocalNoteStore {
    pub fn create_folder(&self, raw: &str) -> Result<MutationResult, String> {
        let _gate = self.lock_gate()?;
        if raw.is_empty() {
            return Ok(self.finish_mutation(Vec::new(), MutationResult::default()));
        }
        let clean = sanitize_typed_folder_name(raw);
        paths::folder_path(&self.root, &clean)?;
        vault_fs::create_dir_all(&self.root, &clean)?;
        Ok(self.finish_mutation(Vec::new(), MutationResult::default()))
    }

    pub fn rename_folder(&self, from: &str, to: &str) -> Result<MutationResult, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        self.recover_renames_locked()?;
        paths::folder_path(&self.root, to)?;
        self.relocate_folder(from, &sanitize_typed_folder_name(to))
    }

    pub fn move_folder(
        &self,
        from: &str,
        destination_parent: &str,
    ) -> Result<MutationResult, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        self.recover_renames_locked()?;
        paths::folder_path(&self.root, from)?;
        let leaf = from.rsplit('/').next().unwrap_or(from);
        let wanted = join_id(destination_parent, leaf);
        let to = paths::unique_folder_path(&self.root, &wanted, Some(from))?;
        self.relocate_folder(from, &to)
    }

    /// Vault mutation guard held, interrupted renames recovered: its checks
    /// and backlink plan read the vault a recovery would still change.
    fn relocate_folder(&self, from: &str, to: &str) -> Result<MutationResult, String> {
        let source = paths::folder_path(&self.root, from)?;
        let destination = paths::folder_path(&self.root, to)?;
        let (note_ids, folders) = vault::note_ids_and_folders(&self.root);
        if !folders.contains(from) {
            return Err("source folder does not exist".to_owned());
        }
        if to.starts_with(&format!("{from}/")) {
            return Err("cannot move a folder into itself or a descendant".to_owned());
        }
        let parent = split_id(to).0;
        if !parent.is_empty() && !folders.contains(&parent) {
            return Err("destination folder does not exist".to_owned());
        }
        if source == destination {
            let mut mutation = self.finish_mutation(Vec::new(), MutationResult::default());
            mutation.final_folder = Some(from.to_owned());
            return Ok(mutation);
        }
        let case_only = vault_fs::same_file(&self.root, from, to);
        if destination.exists() && !case_only {
            return Err("target folder already exists".to_owned());
        }

        validate_rebased_folders(&self.root, &folders, from, to)?;

        let prefix = format!("{from}/");
        let mappings = note_ids
            .into_iter()
            .filter_map(|id| {
                id.strip_prefix(&prefix)
                    .map(|tail| (id.clone(), format!("{to}/{tail}")))
            })
            .collect::<Vec<_>>();
        let relinks = prepare_relinks(&self.root, &mappings)?;
        let mut changes = rename_changes(&mappings);
        changes.extend(
            relinks
                .rewritten
                .keys()
                .map(|id| FileChange::Changed(note_filename(id))),
        );
        self.before_write.before_write(&changes);

        // One directory rename, through the journal's staging (which also
        // makes a case-only rename unambiguous). POSIX rename onto a
        // non-empty dir fails ENOTEMPTY (no clobber); the residual of the
        // exists()-check above is an EMPTY destination dir created in this
        // user-initiated window being replaced — no note bytes are at risk
        // (M17 #8, adjudicated).
        let moved = self.move_journaled(&mappings, Some((from, to)))?;
        let mut mutation = self.finish_mappings(mappings, relinks, None);
        self.commit_journaled(moved, &mut mutation);
        mutation.final_folder = Some(to.to_owned());
        if mutation.folders.iter().any(|folder| folder == from) {
            mutation
                .warnings
                .push(format!("old folder remains at {}", source.display()));
        }
        Ok(mutation)
    }

    pub fn delete_folder(&self, folder: &str) -> Result<MutationResult, String> {
        self.delete_folder_with(folder, |path| {
            remove_folder_moving_files_up(&self.root, path)
        })
    }

    /// Delete every note under `folder` (subfolders included) as if each had been
    /// deleted individually, so sync sees one removal per note. Non-note files
    /// keep the native policy of `delete_folder`: they move up, never deleted.
    pub fn delete_folder_and_notes(&self, folder: &str) -> Result<MutationResult, String> {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        // An interrupted move must not put notes back after the inventory.
        self.recover_renames_locked()?;
        let target = paths::folder_path(&self.root, folder)?;
        let (note_ids, folders) = vault::note_ids_and_folders(&self.root);
        if !folders.contains(folder) {
            return Ok(self.finish_mutation(Vec::new(), MutationResult::default()));
        }
        let prefix = format!("{folder}/");
        let ids = note_ids
            .into_iter()
            .filter(|id| id.starts_with(&prefix))
            .collect::<Vec<_>>();
        let changes = ids
            .iter()
            .map(|id| FileChange::Removed(note_filename(id)))
            .collect::<Vec<_>>();
        self.before_write.before_write(&changes);
        let mut removed = Vec::with_capacity(ids.len());
        let mut warnings = Vec::new();
        let mut failure = None;
        for (id, change) in ids.iter().zip(&changes) {
            if let Err(error) = vault_fs::remove_local(&self.root, &note_filename(id)) {
                failure = Some(error);
                break;
            }
            warnings.extend(self.forget_rename_into(id));
            if let Err(error) = crate::editor_session::terminate_deleted(&self.root, id) {
                warnings.push(error);
            }
            self.search.notify(change);
            removed.push(id.clone());
        }
        let mut twin_moves = Vec::new();
        if failure.is_none() {
            let cleanup = numbered_twin_subfolders(&self.root, folder)
                .and_then(|twins| self.move_up_twin_subfolders(folder, twins, &mut twin_moves))
                .and_then(|()| remove_folder_moving_files_up(&self.root, &target));
            if let Err(error) = cleanup {
                warnings.push(format!("notes deleted, but folder cleanup failed: {error}"));
            }
        }
        let deleted = self.finish_mutation(
            Vec::new(),
            MutationResult {
                removed,
                warnings,
                ..MutationResult::default()
            },
        );
        let mutation = self.merge_twin_moves(deleted, twin_moves);
        match failure {
            Some(error) => Err(format!(
                "deleted {} of {} notes before failing: {error}",
                mutation.removed.len(),
                ids.len()
            )),
            None => Ok(mutation),
        }
    }

    /// Move every note out first, with rollback on a failed move. Only after
    /// all notes are safe does the supplied platform removal policy receive
    /// the remaining tree (desktop trash or native file-preserving move-up).
    pub fn delete_folder_with<F>(
        &self,
        folder: &str,
        remove_tree: F,
    ) -> Result<MutationResult, String>
    where
        F: FnOnce(&Path) -> Result<(), String>,
    {
        let _gate = self.lock_gate()?;
        let _vault_mutation = vault_mutation_guard()?;
        // An interrupted move must not put notes back after the inventory.
        self.recover_renames_locked()?;
        let target = paths::folder_path(&self.root, folder)?;
        let (note_ids, folders) = vault::note_ids_and_folders(&self.root);
        if !folders.contains(folder) {
            return Ok(self.finish_mutation(Vec::new(), MutationResult::default()));
        }
        let parent = split_id(folder).0;
        let twins = numbered_twin_subfolders(&self.root, folder)?;
        for (twin, numbered) in &twins {
            paths::folder_path(&self.root, &join_id(folder, twin))?;
            validate_rebased_folders(
                &self.root,
                &folders,
                &join_id(folder, twin),
                &join_id(&parent, numbered),
            )?;
        }
        let prefix = format!("{folder}/");
        let twin_prefixes = twins
            .iter()
            .map(|(twin, _)| format!("{prefix}{twin}/"))
            .collect::<Vec<_>>();
        let (source_ids, other_ids): (Vec<_>, Vec<_>) = note_ids
            .into_iter()
            .filter(|id| !twin_prefixes.iter().any(|twin| id.starts_with(twin)))
            .partition(|id| id.starts_with(&prefix));
        let mut occupied = other_ids.into_iter().collect::<HashSet<_>>();
        let mut mappings = Vec::with_capacity(source_ids.len());
        for old in source_ids {
            let wanted = join_id(&parent, &old[prefix.len()..]);
            let destination = paths::unique_against(&wanted, &occupied);
            occupied.insert(destination.clone());
            mappings.push((old, destination));
        }

        let relinks = prepare_relinks(&self.root, &mappings)?;
        let mut changes = rename_changes(&mappings);
        changes.extend(
            relinks
                .rewritten
                .keys()
                .map(|id| FileChange::Changed(note_filename(id))),
        );
        self.before_write.before_write(&changes);
        let moved = self.move_journaled(&mappings, None)?;
        let finish = || {
            let mut mutation = self.finish_mappings(mappings, relinks, None);
            self.commit_journaled(moved, &mut mutation);
            mutation
        };
        // Twins move after this step's backlink rewrites land, so theirs read the
        // final text; without twins the tree goes first, so one projection sees it.
        let mut twin_moves = Vec::new();
        let (cleanup, mut mutation) = if twins.is_empty() {
            let cleanup = remove_tree(&target);
            (cleanup, finish())
        } else {
            let mutation = finish();
            let cleanup = self
                .move_up_twin_subfolders(folder, twins, &mut twin_moves)
                .and_then(|()| remove_tree(&target));
            (cleanup, mutation)
        };
        mutation.warnings.extend(
            cleanup
                .err()
                .map(|error| format!("notes moved, but folder cleanup failed: {error}")),
        );
        Ok(self.merge_twin_moves(mutation, twin_moves))
    }
}

/// Native folder deletion keeps attachments in the vault, and leaves a tree
/// holding a symlink whole for manual recovery.
fn remove_folder_moving_files_up(root: &Path, folder: &Path) -> Result<(), String> {
    if !is_left_in_place(folder)? {
        return Ok(());
    }
    let parent = folder.parent().ok_or("folder has no parent")?;
    refuse_symlinks_in(folder)?;
    move_remaining_files(root, folder, parent)?;
    remove_empty_folder_tree(root, folder)
}

fn refuse_symlinks_in(folder: &Path) -> Result<(), String> {
    for entry in walkdir::WalkDir::new(folder) {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().is_symlink() {
            return Err(format!(
                "folder contains a symlink: {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

/// Notes have already moved through the normal collision/relink workflow;
/// move every remaining regular file under `from` to the same relative
/// location under `to`. A collision gets a numbered name and never replaces
/// existing bytes. If an unusual entry cannot move, leave the source tree in
/// place for manual recovery.
fn move_remaining_files(root: &Path, from: &Path, to: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().is_file() {
            files.push(entry.path().to_owned());
        }
    }
    files.sort();
    for source in files {
        // A file no vault name can address (not UTF-8) cannot move; the error
        // leaves the folder in place for manual recovery.
        let source_relative = vault_name(root, &source)?;
        let tail = source
            .strip_prefix(from)
            .map_err(|error| error.to_string())?;
        let wanted = to.join(tail);
        let name = wanted
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("attachment has no filename")?;
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
            _ => (name, String::new()),
        };
        for attempt in 1.. {
            let destination = if attempt == 1 {
                wanted.clone()
            } else {
                let suffix = format!("-{attempt}{extension}");
                let mut end = stem.len().min(255usize.saturating_sub(suffix.len()));
                while !stem.is_char_boundary(end) {
                    end -= 1;
                }
                wanted.with_file_name(format!("{}{suffix}", &stem[..end]))
            };
            let relative = vault_name(root, &destination)?;
            if vault_fs::exists(root, &relative)? {
                continue;
            }
            if vault_fs::move_no_replace(root, &source_relative, &relative)? {
                break;
            }
            if !vault_fs::exists(root, &source_relative)? {
                return Err(format!(
                    "attachment disappeared during folder deletion: {source_relative}"
                ));
            }
        }
    }
    Ok(())
}

fn remove_empty_folder_tree(root: &Path, folder: &Path) -> Result<(), String> {
    let mut directories = walkdir::WalkDir::new(folder)
        .into_iter()
        .map(|entry| {
            entry
                .map(|entry| entry.path().to_owned())
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for directory in directories {
        vault_fs::remove_dir(root, &vault_name(root, &directory)?, false)?;
    }
    Ok(())
}

/// The journal prunes a folder its moved notes left empty.
fn is_left_in_place(folder: &Path) -> Result<bool, String> {
    folder.try_exists().map_err(|error| error.to_string())
}
