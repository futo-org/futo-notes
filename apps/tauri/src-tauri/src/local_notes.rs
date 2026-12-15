//! Thin desktop projection of the shared local-note store.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futo_notes_store::{
    BeforeWrite, BootstrapResult, FileChange, ListingSnapshot, LocalNoteStore, MutationResult,
    NoteRename, NoteSortOrder, ResetError, SearchHit, Snapshot, VaultFile,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::application_state::AppState;
use crate::background_tasks::blocking;
use crate::filesystem_watcher::WatcherSuppression;

struct DesktopBeforeWrite(WatcherSuppression);

impl BeforeWrite for DesktopBeforeWrite {
    fn before_write(&self, changes: &[FileChange]) {
        for change in changes {
            match change {
                FileChange::Changed(path) | FileChange::Removed(path) => self.0.register(path),
                FileChange::Renamed { from, to } => {
                    self.0.register(from);
                    self.0.register(to);
                }
            }
        }
    }
}

struct ActiveStore {
    root: PathBuf,
    store: Arc<LocalNoteStore>,
}

#[derive(Default)]
pub(crate) struct NoteStoreState {
    active: Mutex<Option<ActiveStore>>,
    startup_listing: Mutex<Option<(PathBuf, ListingSnapshot)>>,
}

impl NoteStoreState {
    fn get(
        &self,
        app: &AppHandle,
        suppression: WatcherSuppression,
    ) -> Result<Arc<LocalNoteStore>, String> {
        let root = crate::vault_location::root(app)?;
        let mut active = self
            .active
            .lock()
            .map_err(|_| "local-note store lock poisoned".to_owned())?;
        if let Some(active) = active.as_ref() {
            if active.root == root {
                return Ok(active.store.clone());
            }
        }
        let store = Arc::new(LocalNoteStore::with_before_write(
            root.clone(),
            Arc::new(DesktopBeforeWrite(suppression)),
        ));
        *active = Some(ActiveStore {
            root,
            store: store.clone(),
        });
        Ok(store)
    }

    /// The registry lock is released first: observing a rename waits for the
    /// store's gate, and nothing else may wait on this lock behind it.
    pub(crate) fn observe(&self, change: FileChange) {
        if let Some(store) = self.active_store() {
            store.observe_external_change(change);
        }
    }

    /// After a sync cycle, before the page hears of it: the open editor follows
    /// the cycle's renames (`LocalNoteStore::follow_sync_renames`), so its next
    /// timed save cannot recreate a name a peer renamed away. The page's
    /// projection repeats it, a no-op.
    pub(crate) fn follow_sync_renames(&self, summary: &futo_notes_sync::SyncSummary) {
        let Some(store) = self.active_store() else {
            return;
        };
        let renamed = summary
            .renamed
            .iter()
            .map(|pair| futo_notes_store::NoteRename {
                from: pair.from_id.clone(),
                to: pair.to_id.clone(),
            })
            .collect::<Vec<_>>();
        if let Err(error) = store.follow_sync_renames(&renamed, &summary.deleted_ids) {
            futo_notes_core::log_to_stderr!("the editor could not follow sync's renames: {error}");
        }
    }

    /// The store, the registry lock released: following waits for its gate.
    pub(crate) fn active_store(&self) -> Option<Arc<LocalNoteStore>> {
        let active = self.active.lock().ok()?;
        active.as_ref().map(|active| active.store.clone())
    }

    fn cache_startup_listing(&self, root: PathBuf, listing: ListingSnapshot) {
        if let Ok(mut cached) = self.startup_listing.lock() {
            *cached = Some((root, listing));
        }
    }

    fn take_startup_listing(&self, root: &std::path::Path) -> Option<ListingSnapshot> {
        let mut cached = self.startup_listing.lock().ok()?;
        if cached
            .as_ref()
            .is_some_and(|(cached_root, _)| cached_root == root)
        {
            cached.take().map(|(_, listing)| listing)
        } else {
            None
        }
    }
}

pub(crate) fn store(app: &AppHandle, state: &AppState) -> Result<Arc<LocalNoteStore>, String> {
    state.notes.get(app, state.watcher.suppression())
}

fn search_index_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = crate::vault_location::environment_data_dir().map_or_else(
        || app.path().app_data_dir().map_err(|error| error.to_string()),
        Ok,
    )?;
    let directory = base.join("search");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory)
}

pub(crate) fn init_on_startup(app: &AppHandle) {
    let app = app.clone();
    let _ = crate::background_tasks::spawn("futo-local-notes-listing", move || {
        let state: State<'_, AppState> = app.state();
        if let Ok(store) = store(&app, &state) {
            let root = store.root().to_owned();
            state
                .notes
                .cache_startup_listing(root, store.startup_listing());
        }
    });
}

#[tauri::command]
pub async fn local_notes_bootstrap(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BootstrapResult, String> {
    let store = store(&app, &state)?;
    // `store()` may have switched roots after a vault-location change. Search
    // startup is idempotent for an existing store and started for a new one —
    // but BEST-EFFORT: a failed index open must never fail bootstrap and leave
    // the vault rendering empty (A3). The shared store rule warns and continues
    // (and search self-heals on the retry cooldown); the desktop no longer
    // propagates the error with `?`.
    let index_dir = search_index_dir(&app)?;
    // Readiness is served by `local_notes_wait_until_search_ready`; nothing
    // listens for a status event, so the observer is a no-op.
    blocking(move || store.bootstrap_with_search(index_dir, Arc::new(|_| {}))).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DesktopListingSnapshot {
    notes: Vec<(String, String, String, i64)>,
    folders: Vec<String>,
}

impl From<futo_notes_store::ListingSnapshot> for DesktopListingSnapshot {
    fn from(snapshot: futo_notes_store::ListingSnapshot) -> Self {
        Self {
            notes: snapshot
                .notes
                .into_iter()
                .map(|note| (note.id, note.title, note.folder, note.modified_ms))
                .collect(),
            folders: snapshot.folders,
        }
    }
}

/// The persisted order arrives with this first call, so the listing computed at
/// process start is re-sorted rather than rescanned.
#[tauri::command]
pub(crate) async fn local_notes_startup_listing(
    app: AppHandle,
    state: State<'_, AppState>,
    order: NoteSortOrder,
) -> Result<DesktopListingSnapshot, String> {
    let store = store(&app, &state)?;
    let cached = state.notes.take_startup_listing(store.root());
    blocking(move || {
        store
            .startup_listing_in_order(order, cached)
            .map(DesktopListingSnapshot::from)
    })
    .await
}

#[tauri::command]
pub(crate) async fn local_notes_set_sort_order(
    app: AppHandle,
    state: State<'_, AppState>,
    order: NoteSortOrder,
) -> Result<Snapshot, String> {
    let store = store(&app, &state)?;
    blocking(move || store.set_sort_order(order)).await
}

#[tauri::command]
pub(crate) async fn local_notes_recent_ids(
    app: AppHandle,
    state: State<'_, AppState>,
    limit: usize,
) -> Result<Vec<String>, String> {
    let store = store(&app, &state)?;
    blocking(move || Ok(store.recent_note_ids(limit))).await
}

#[tauri::command]
pub async fn local_notes_snapshot(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Snapshot, String> {
    let store = store(&app, &state)?;
    blocking(move || store.snapshot()).await
}

#[tauri::command]
pub async fn local_notes_inventory(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<VaultFile>, String> {
    let store = store(&app, &state)?;
    blocking(move || Ok(store.inventory())).await
}

/// A pending crash report with user data replaced by placeholders; `None`
/// for an unrecognized filename or a report that is not a JSON object.
#[tauri::command]
pub async fn local_notes_scrub_crash_report(
    app: AppHandle,
    state: State<'_, AppState>,
    filename: String,
    report_json: String,
) -> Result<Option<String>, String> {
    let store = store(&app, &state)?;
    blocking(move || Ok(store.scrub_crash_report(&filename, &report_json))).await
}

#[tauri::command]
pub async fn local_notes_read(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    let store = store(&app, &state)?;
    blocking(move || store.read(&id)).await
}

#[tauri::command]
pub async fn local_notes_exists(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    let store = store(&app, &state)?;
    blocking(move || Ok(store.exists(&id))).await
}

#[tauri::command]
pub async fn local_notes_import_external(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || store.import_markdown(std::path::Path::new(&path))).await
}

#[tauri::command]
pub async fn local_notes_save(
    app: AppHandle,
    state: State<'_, AppState>,
    original_id: Option<String>,
    wanted_id: String,
    content: String,
    modified_ms: Option<i64>,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || {
        store.save_unattached(original_id.as_deref(), &wanted_id, &content, modified_ms)
    })
    .await
}

#[tauri::command]
pub async fn local_notes_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || {
        store.delete_with(&id, |path| crate::system_trash::delete(path, "note-delete"))
    })
    .await
}

#[tauri::command]
pub async fn local_notes_move(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    wanted_id: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || store.rename(&id, &wanted_id)).await
}

#[tauri::command]
pub async fn local_notes_create_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || store.create_folder(&path)).await
}

#[tauri::command]
pub async fn local_notes_rename_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || store.rename_folder(&from, &to)).await
}

#[tauri::command]
pub async fn local_notes_move_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    from: String,
    destination_parent: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || store.move_folder(&from, &destination_parent)).await
}

#[tauri::command]
pub async fn local_notes_delete_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || {
        store.delete_folder_with(&path, |folder| {
            crate::system_trash::delete(folder, "folder-delete")
        })
    })
    .await
}

/// Why a full reset failed, on the wire. `incomplete` carries the count the
/// failure message shows; `reason` in either is only for the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ResetFailure {
    Failed {
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    Incomplete {
        notes_left: Option<usize>,
        reason: String,
    },
}

impl From<String> for ResetFailure {
    fn from(reason: String) -> Self {
        Self::Failed { reason }
    }
}

#[tauri::command]
pub async fn local_notes_reset(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), ResetFailure> {
    let store = store(&app, &state)?;
    let editor = state.editor.clone();
    let suppression = state.watcher.suppression();
    // In this order: the reset ends the attachment under its gate, discarding the
    // draft, so dropping the worker afterwards closes it without writing (M4).
    let reset = blocking(move || {
        let reset = store.reset();
        if reset.is_err() {
            suppression.forget_paths_still_on_disk(store.root());
        } else {
            editor.close_all();
        }
        Ok(reset)
    })
    .await?;
    reset.map_err(|error| match error {
        ResetError::Incomplete { notes_left, reason } => {
            ResetFailure::Incomplete { notes_left, reason }
        }
        ResetError::Failed(reason) => ResetFailure::Failed { reason },
    })
}

#[tauri::command]
pub async fn local_notes_search(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, String> {
    let store = store(&app, &state)?;
    blocking(move || store.search(&query, limit)).await
}

/// The engine-owned bounded readiness wait (issue #35). Runs on the blocking
/// pool because the wait can hold its thread for up to `timeout_ms`.
#[tauri::command]
pub async fn local_notes_wait_until_search_ready(
    app: AppHandle,
    state: State<'_, AppState>,
    timeout_ms: u64,
) -> Result<bool, String> {
    let store = store(&app, &state)?;
    blocking(move || Ok(store.wait_until_search_ready(timeout_ms))).await
}

#[tauri::command]
pub async fn local_notes_rescan(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    store(&app, &state)?.rebuild_search();
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRenamePair {
    pub from_id: String,
    pub to_id: String,
}

fn local_notes_refresh_external_changes_impl(
    store: &LocalNoteStore,
    updated_ids: &[String],
    deleted_ids: &[String],
    renamed: Vec<ExternalRenamePair>,
) -> Result<MutationResult, String> {
    let renamed = renamed
        .into_iter()
        .map(|pair| NoteRename {
            from: pair.from_id,
            to: pair.to_id,
        })
        .collect::<Vec<_>>();
    store.refresh_external_changes(updated_ids, deleted_ids, &renamed)
}

#[tauri::command]
pub async fn local_notes_refresh_external_changes(
    app: AppHandle,
    state: State<'_, AppState>,
    updated_ids: Vec<String>,
    deleted_ids: Vec<String>,
    renamed: Vec<ExternalRenamePair>,
) -> Result<MutationResult, String> {
    let store = store(&app, &state)?;
    blocking(move || {
        local_notes_refresh_external_changes_impl(&store, &updated_ids, &deleted_ids, renamed)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    fn temp_root() -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "futo-notes-tauri-flush-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// Observing a rename waits for the store's gate and the vault guard: a
    /// watcher thread that did so holding the registry lock stalled every
    /// command that looks the store up.
    #[test]
    fn observing_a_change_never_holds_the_store_registry_while_it_waits() {
        let root = temp_root();
        let notes = std::sync::Arc::new(NoteStoreState::default());
        *notes.active.lock().unwrap() = Some(ActiveStore {
            root: root.clone(),
            store: Arc::new(LocalNoteStore::new(root.clone())),
        });
        let vault = futo_notes_core::files::vault_mutation_guard().unwrap();
        let observing = {
            let notes = notes.clone();
            std::thread::spawn(move || {
                notes.observe(FileChange::Renamed {
                    from: "a.md".into(),
                    to: "b.md".into(),
                });
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        let registry_free = notes.active.try_lock().is_ok();
        drop(vault);
        observing.join().unwrap();
        assert!(
            registry_free,
            "the watcher held the store registry while it waited"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn desktop_projection_registers_both_sides_of_a_rename() {
        let suppression = WatcherSuppression::default();
        DesktopBeforeWrite(suppression.clone()).before_write(&[FileChange::Renamed {
            from: "old.md".into(),
            to: "new.md".into(),
        }]);
        assert!(suppression.contains("old.md"));
        assert!(suppression.contains("new.md"));
    }

    #[test]
    fn startup_listing_serializes_all_fields_in_engine_order() {
        let result = DesktopListingSnapshot::from(ListingSnapshot {
            notes: vec![
                futo_notes_store::NoteListingMetadata {
                    id: "Folder/Newer".to_owned(),
                    title: "Newer".to_owned(),
                    folder: "Folder".to_owned(),
                    modified_ms: 20,
                },
                futo_notes_store::NoteListingMetadata {
                    id: "Older".to_owned(),
                    title: "Older".to_owned(),
                    folder: String::new(),
                    modified_ms: 10,
                },
            ],
            folders: vec!["Folder".to_owned()],
        });

        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "notes": [
                    ["Folder/Newer", "Newer", "Folder", 20],
                    ["Older", "Older", "", 10]
                ],
                "folders": ["Folder"]
            })
        );
    }

    #[test]
    fn startup_listing_cache_is_root_scoped_and_consumed_once() {
        let root = temp_root();
        let other = temp_root();
        let store = LocalNoteStore::new(root.clone());
        store.write("Note", "body", None).unwrap();
        let state = NoteStoreState::default();
        state.cache_startup_listing(root.clone(), store.startup_listing());

        assert!(state.take_startup_listing(&other).is_none());
        assert_eq!(state.take_startup_listing(&root).unwrap().notes.len(), 1);
        assert!(state.take_startup_listing(&root).is_none());

        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// The shell's rename pairs reach the engine field for field. What the
    /// engine does with them is owned by futo-notes-store's
    /// `reported_external_changes_*` tests.
    #[test]
    fn refresh_external_changes_impl_hands_renames_to_the_engine() {
        let root = temp_root();
        let store = LocalNoteStore::new(root.clone());
        store.write("Old", "body", Some(10)).unwrap();
        std::fs::rename(root.join("Old.md"), root.join("New.md")).unwrap();

        let rename = ExternalRenamePair {
            from_id: "Old".to_owned(),
            to_id: "New".to_owned(),
        };
        let mutation = local_notes_refresh_external_changes_impl(
            &store,
            &["New".to_owned()],
            &[],
            vec![rename],
        )
        .unwrap();

        assert_eq!(
            mutation.renamed,
            [NoteRename {
                from: "Old".to_owned(),
                to: "New".to_owned(),
            }]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
