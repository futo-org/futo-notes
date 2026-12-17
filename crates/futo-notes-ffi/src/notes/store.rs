use std::path::PathBuf;
use std::sync::Arc;

use futo_notes_store as store;

use crate::RenamePair;

use super::{
    FlushDraftResult, MergedDraftResult, NoteBootstrap, NoteError, NoteMutation, NoteSnapshot,
    NoteSortOrder, SearchHit, VaultDestinationInspection, VaultMigrationFinalization,
    VaultMigrationOutcome,
};

#[derive(uniffi::Object)]
pub struct NoteStore {
    inner: Arc<store::LocalNoteStore>,
}

/// Project a workflow result for the shells. When the workflow rewrote the
/// final note's own links, the shells also need the bytes it left: an open
/// editor's baseline is what the file now holds, not what it last wrote.
pub(crate) fn project_mutation(
    store: &store::LocalNoteStore,
    mutation: store::MutationResult,
) -> NoteMutation {
    let body = mutation
        .final_id
        .as_ref()
        .filter(|id| mutation.relinked.contains(id))
        .and_then(|id| store.read(id).ok());
    let mut projected = NoteMutation::from(mutation);
    projected.final_body = body;
    projected
}

impl NoteStore {
    fn project(&self, mutation: store::MutationResult) -> NoteMutation {
        project_mutation(&self.inner, mutation)
    }
}

#[uniffi::export]
impl NoteStore {
    #[uniffi::constructor]
    pub fn new(notes_root: String) -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(store::LocalNoteStore::new(PathBuf::from(notes_root))),
        })
    }

    /// A folder the user already had, opened in place: never renamed into,
    /// recreated, or emptied of anything but its notes and the app's own files.
    #[uniffi::constructor]
    pub fn adopted(notes_root: String) -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(store::LocalNoteStore::adopted(PathBuf::from(notes_root))),
        })
    }

    /// Has this store refuse a Full reset and every editor save while its folder
    /// belongs to the other kind of build (`futo_notes_core::files::folder_owner`):
    /// the shell checked at open, but a folder at this path can be swapped for a
    /// production install's since. A refused save fails as a failed save (the
    /// draft stays in memory), a refused reset removes nothing. Call it for Device
    /// storage only (the shell marks no other folder), with the build's
    /// applicationId and its own default device folder; a production applicationId
    /// is never refused.
    pub fn set_folder_owner(&self, identifier: String, own_default_folder: Option<String>) {
        let own_default_folder = own_default_folder.map(PathBuf::from);
        self.inner.set_owner_guard(Arc::new(move |root, reach| {
            crate::sync::folder_owner_check(&identifier, own_default_folder.as_deref(), root, reach)
        }));
    }

    pub fn open_editor(
        &self,
        id: String,
    ) -> Result<Arc<crate::NativeEditorSession>, crate::EditorSessionError> {
        crate::NativeEditorSession::open(&self.inner, &id)
    }

    /// Open a chat over this store. `None` starts a new conversation; `Some` resumes an
    /// exported one. Callbacks run on an agent runtime thread.
    pub fn open_chat(
        &self,
        conversation_json: Option<String>,
        listener: Box<dyn crate::ChatListener>,
    ) -> Result<Arc<crate::ChatSession>, crate::ChatError> {
        crate::agent::open_chat_session(&self.inner, conversation_json, listener)
    }

    /// A long note's first screens, to show read-only while `open_editor`
    /// runs; `None` for a short note, one with no safe cut, or a failed read
    /// (the whole open then reports it). Blocking file I/O.
    pub fn quick_open_editor(&self, id: String) -> Option<crate::EditorQuickOpen> {
        self.inner
            .quick_open_editor(&id)
            .ok()
            .flatten()
            .map(Into::into)
    }

    /// Read a note once for its editor: `quick_open_view` takes these bytes, and so does
    /// `open_editor_read` once they were shown, so input made on the first screens applies to
    /// the text it was made on (#392). A failed read has no first screens; the open reports it.
    /// Blocking file I/O.
    pub fn read_for_editor(&self, id: String) -> Arc<crate::EditorNoteRead> {
        Arc::new(crate::EditorNoteRead(self.inner.read_for_editor(&id)))
    }

    /// The first screens of `read` (`quick_open_editor`), with their spans planned in UTF-16
    /// units (`host::plan_quick_open`); `None` for a short note or one with no safe cut.
    pub fn quick_open_view(
        &self,
        read: Arc<crate::EditorNoteRead>,
    ) -> Option<crate::EditorQuickView> {
        self.inner.quick_open_read(&read.0).map(Into::into)
    }

    /// `open_editor`, on the bytes `read` holds when its first screens were shown (take them
    /// first). A write since is then merged or parked by the session's first save, which is due
    /// at once.
    pub fn open_editor_read(
        &self,
        read: Arc<crate::EditorNoteRead>,
    ) -> Result<Arc<crate::NativeEditorSession>, crate::EditorSessionError> {
        crate::NativeEditorSession::open_read(&self.inner, &read.0)
    }

    /// Search startup is best effort so index availability never gates the note snapshot.
    pub fn bootstrap(
        &self,
        index_dir: String,
        order: NoteSortOrder,
    ) -> Result<NoteBootstrap, NoteError> {
        self.inner
            .bootstrap_with_search_in_order(
                order.into(),
                PathBuf::from(index_dir),
                Arc::new(|_| {}),
            )
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn set_sort_order(&self, order: NoteSortOrder) -> Result<NoteSnapshot, NoteError> {
        self.inner
            .set_sort_order(order.into())
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// A vanished root is an error, never an empty list that reads as every
    /// note deleted.
    pub fn scan(&self) -> Result<NoteSnapshot, NoteError> {
        self.inner
            .snapshot()
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// A missing note reads as empty; one that exists but cannot be decoded is
    /// an error, so the editor never opens it as a blank page.
    pub fn read(&self, id: String) -> Result<String, NoteError> {
        self.inner.read(&id).map_err(NoteError::from)
    }

    pub fn read_if_exists(&self, id: String) -> Result<Option<String>, NoteError> {
        self.inner.read_existing(&id).map_err(NoteError::from)
    }

    pub fn exists(&self, id: String) -> bool {
        self.inner.exists(&id)
    }

    pub fn refresh_external_changes(
        &self,
        updated_ids: Vec<String>,
        deleted_ids: Vec<String>,
        renamed: Vec<RenamePair>,
    ) -> Result<NoteMutation, NoteError> {
        let renamed = renamed
            .into_iter()
            .map(|pair| store::NoteRename {
                from: pair.from_id,
                to: pair.to_id,
            })
            .collect::<Vec<_>>();
        self.inner
            .refresh_external_changes(&updated_ids, &deleted_ids, &renamed)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// A shell's rescan of changes another app made: projected as they are on
    /// disk, never pruning a folder a deleted note left empty.
    pub fn refresh_disk_changes(
        &self,
        updated_ids: Vec<String>,
        deleted_ids: Vec<String>,
    ) -> Result<NoteMutation, NoteError> {
        self.inner
            .refresh_disk_changes(&updated_ids, &deleted_ids)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn write(&self, id: String, content: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .write(&id, &content, None)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// THE draft-saving verb (persist-or-park, ADR-0001 / issue #37): the
    /// whole wrote/converged/recreated/parked composition runs under the
    /// engine's per-workflow serialization, so shells never stitch the raw
    /// primitives together across FFI calls.
    pub fn flush_draft(
        &self,
        id: String,
        base: String,
        content: String,
    ) -> Result<FlushDraftResult, NoteError> {
        self.inner
            .flush_draft(&id, &base, &content)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// Merge-aware saving for consumers that adopt authoritative source safely.
    pub fn flush_draft_merged(
        &self,
        id: String,
        base: String,
        content: String,
    ) -> Result<MergedDraftResult, NoteError> {
        self.inner
            .flush_draft_merged(&id, &base, &content)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn save_draft_as(
        &self,
        id: String,
        wanted_id: String,
        base: String,
        content: String,
    ) -> Result<NoteMutation, NoteError> {
        self.inner
            .save_draft_as(&id, &wanted_id, &base, &content)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn move_draft(
        &self,
        id: String,
        folder: String,
        base: String,
        content: String,
    ) -> Result<NoteMutation, NoteError> {
        self.inner
            .move_draft(&id, &folder, &base, &content)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn create_note(
        &self,
        title: String,
        folder: String,
        content: String,
    ) -> Result<NoteMutation, NoteError> {
        self.inner
            .create(&folder, &title, &content)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn delete(&self, id: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .delete(&id)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// Delete the note only if it is still empty when the gate is held; a note with
    /// content is kept and the mutation is empty.
    pub fn delete_if_empty(&self, id: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .delete_if_empty(&id)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn rename(&self, old_id: String, new_id: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .rename(&old_id, &new_id)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn move_note(&self, id: String, folder: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .move_note(&id, &folder)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn create_folder(&self, path: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .create_folder(&path)
            .map(Into::into)
            .map_err(NoteError::from)
    }

    pub fn rename_folder(&self, from: String, to: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .rename_folder(&from, &to)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn move_folder(
        &self,
        from: String,
        destination_parent: String,
    ) -> Result<NoteMutation, NoteError> {
        self.inner
            .move_folder(&from, &destination_parent)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    /// Moves contained notes to the parent and rewrites their links before removing the folder.
    pub fn delete_folder(&self, folder: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .delete_folder(&folder)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    /// Permanently deletes every note under the folder (subfolders included), then removes the
    /// folder. Non-note files move to the parent instead of being deleted.
    pub fn delete_folder_and_notes(&self, folder: String) -> Result<NoteMutation, NoteError> {
        self.inner
            .delete_folder_and_notes(&folder)
            .map(|mutation| self.project(mutation))
            .map_err(NoteError::from)
    }

    pub fn reset(&self) -> Result<(), NoteError> {
        self.inner.reset().map_err(NoteError::from)
    }

    /// Whether `reset` would be refused by the folder owner rule
    /// (`set_folder_owner`), writing nothing. Ask it before any reset step that
    /// changes state (stopping sync, dropping its password): a refused reset
    /// must leave those as they were. Blocking file I/O.
    pub fn check_reset(&self) -> Result<(), NoteError> {
        self.inner.check_reset().map_err(NoteError::from)
    }

    pub fn inspect_vault_destination(&self, destination: String) -> VaultDestinationInspection {
        self.inner
            .inspect_vault_destination(&PathBuf::from(destination))
            .into()
    }

    pub fn vault_copy_matches(&self, destination: String) -> bool {
        self.inner.vault_copy_matches(&PathBuf::from(destination))
    }

    pub fn stage_vault_migration(
        &self,
        destination: String,
        allow_destination_creation: bool,
        resume_installed_copy: bool,
    ) -> Result<VaultMigrationOutcome, NoteError> {
        let destination = PathBuf::from(destination);
        let outcome = if resume_installed_copy {
            self.inner.resume_vault_migration(&destination)
        } else {
            self.inner
                .stage_vault_migration(&destination, allow_destination_creation)
        };
        outcome.map(Into::into).map_err(NoteError::from)
    }

    pub fn finalize_vault_migration(
        &self,
        destination: String,
        allow_source_removal: bool,
        allow_destination_creation: bool,
    ) -> Result<VaultMigrationFinalization, NoteError> {
        self.inner
            .finalize_vault_migration(
                &PathBuf::from(destination),
                allow_source_removal,
                allow_destination_creation,
            )
            .map(Into::into)
            .map_err(NoteError::from)
    }

    /// A pending crash report with user data replaced by placeholders, or
    /// `None` for an unrecognized filename or a report that is not a JSON object.
    /// Walks the vault: call off the main thread.
    pub fn scrub_crash_report(&self, filename: String, report_json: String) -> Option<String> {
        self.inner.scrub_crash_report(&filename, &report_json)
    }

    pub fn scrub_crash_report_with_vault_listing(
        &self,
        filename: String,
        report_json: String,
    ) -> Option<String> {
        self.inner
            .scrub_crash_report_with_vault_listing(&filename, &report_json)
    }

    pub fn search(&self, query: String, limit: Option<u32>) -> Result<Vec<SearchHit>, NoteError> {
        self.inner
            .search(&query, limit.map(|value| value as usize))
            .map(|hits| hits.into_iter().map(Into::into).collect())
            .map_err(NoteError::from)
    }

    /// Bounded, engine-owned wait for keyword readiness (replaces the former
    /// per-shell poll loops). Blocking — call off the main thread, exactly
    /// like `search`.
    pub fn wait_until_search_ready(&self, timeout_ms: u64) -> bool {
        self.inner.wait_until_search_ready(timeout_ms)
    }

    pub fn rescan(&self) {
        self.inner.rebuild_search();
    }
}
