pub mod app_files;
pub(crate) mod atomic_write;
pub mod folder_owner;
mod parked_backup;
mod paths;
mod timestamps;
mod vault_lock;

pub use atomic_write::{
    move_no_replace, rename_through_temp, write_atomic_bytes, write_atomic_private_text,
    write_atomic_text,
};
// The title rules live in futo-notes-model (pure, wasm-safe); the path layer builds on them.
pub use futo_notes_model::title::{
    collides_but_differs, collision_key, is_valid_title, is_windows_reserved_name, sanitize_title,
    validate_title, FilenameIssue, FilenameIssueKind, FALLBACK_TITLE, MAX_FOLDER_DEPTH,
    MAX_TITLE_LENGTH,
};
pub use parked_backup::{
    recover_parked_backups_locked, recover_parked_folder_locked, RecoveredBackup,
};
pub use paths::{
    classify_incoming_sync_path, ensure_safe_note_id, note_id_from_filename,
    note_id_from_relative_path, safe_appdata_path, safe_note_path, IncomingSyncPath,
    IGNORE_NOT_A_NOTE, IGNORE_UNPORTABLE_NAME, NAME_MAX,
};
pub use timestamps::{file_mtime_ms, now_ms, set_file_mtime_ms};
pub use vault_lock::{note_moved, on_note_moved, vault_mutation_guard};

pub mod rename_journal;
pub mod vault_fs;
