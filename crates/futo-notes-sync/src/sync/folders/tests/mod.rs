use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use futo_notes_core::files::IGNORE_NOT_A_NOTE;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::checkpoint::FolderState;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "futo-sync-folders-test-{}-{}-{n}",
            std::process::id(),
            futo_notes_core::files::now_ms()
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// A root that keeps `Plans` and `plans` as two folders, for the rules of
    /// a disk that tells spellings apart. None, with a loud skip, where the
    /// temp dir folds case (macOS); the case-insensitive rules run there.
    #[allow(clippy::print_stderr)] // A silent pass would prove nothing.
    fn case_sensitive(test: &str) -> Option<Self> {
        let root = Self::new();
        root.dir("probe");
        if std::fs::create_dir(root.0.join("PROBE")).is_err() {
            eprintln!("[skip] {test}: the temp dir folds case");
            return None;
        }
        std::fs::remove_dir(root.0.join("PROBE")).unwrap();
        std::fs::remove_dir(root.0.join("probe")).unwrap();
        Some(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn dir(&self, relative: &str) {
        std::fs::create_dir_all(self.0.join(relative)).unwrap();
    }

    fn file(&self, relative: &str, body: &str) {
        std::fs::write(self.0.join(relative), body).unwrap();
    }

    fn exists(&self, relative: &str) -> bool {
        self.0.join(relative).exists()
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn no_pre(_: &str) {}

fn state(folders: FolderState) -> ConnectedState {
    ConnectedState {
        base_url: "http://127.0.0.1:1".into(),
        token: "token".into(),
        user_id: "user".into(),
        collection_id: "collection".into(),
        vault_key: [7; 32],
        object_map: HashMap::new(),
        pending_creates: HashMap::new(),
        max_version: 0,
        pull_cursor: 0,
        oversize_skip: HashMap::new(),
        storage: None,
        checkpoint: Default::default(),
        folders,
    }
}

fn recorded(entries: &[(&str, &str)]) -> FolderState {
    let mut folders = FolderState::adopted_for_tests();
    for (folder, object_id) in entries {
        folders
            .records
            .entry((*folder).to_owned())
            .or_default()
            .insert((*object_id).to_owned(), 1);
    }
    folders
}

fn object(id: &str) -> Object {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "version": 1,
        "change_seq": 1,
        "blob_key": format!("{id}-blob"),
        "size_bytes": 0,
        "updated_at": "2026-11-19T00:00:00Z",
    }))
    .unwrap()
}

fn removal(folder: &str, object_id: &str) -> Removal {
    Removal {
        folder: folder.to_owned(),
        object_id: object_id.to_owned(),
        change_seq: 7,
    }
}

mod names;
mod push;
mod records;
mod removal;
mod respell_crash;
mod respell_nested;
