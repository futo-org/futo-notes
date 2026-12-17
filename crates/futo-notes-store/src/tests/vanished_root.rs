use super::*;
use crate::editor_session::EditorStoreError;
use futo_notes_editor::{DisplayOffset, DisplayRange, Revision};
use std::time::Duration;

/// A folder deleted or ejected while the app runs: every command names it
/// missing, so the shell shows its missing-folder screen instead of failing
/// saves as stray I/O errors and opening notes blank. Neither kind of root is
/// recreated mid-session; only bootstrap creates a built-in one.
#[test]
fn a_root_that_vanishes_after_bootstrap_answers_missing_and_is_not_recreated() {
    for adopted in [false, true] {
        let parent = TestRoot::new();
        let root = parent.0.join("Notes");
        fs::create_dir(&root).unwrap();
        let store = if adopted {
            LocalNoteStore::adopted(root.clone())
        } else {
            LocalNoteStore::new(root.clone())
        };
        store.bootstrap().unwrap();
        store.write("plan", "body", None).unwrap();
        let mut editor = store.open_editor("plan").unwrap();
        editor
            .replace(
                Revision(0),
                DisplayRange {
                    start: DisplayOffset(0),
                    end: DisplayOffset(0),
                },
                "edit ",
            )
            .unwrap();
        fs::remove_dir_all(&root).unwrap();

        let missing = Some(VAULT_ROOT_MISSING);
        assert_eq!(
            store.read("plan").err().as_deref(),
            missing,
            "read, adopted={adopted}"
        );
        assert_eq!(store.write("plan", "edit", None).err().as_deref(), missing);
        assert_eq!(
            store.flush_draft("plan", "body", "edit").err().as_deref(),
            missing
        );
        assert_eq!(store.create("", "new", "").err().as_deref(), missing);
        assert_eq!(store.rename("plan", "other").err().as_deref(), missing);
        assert_eq!(store.delete("plan").err().as_deref(), missing);
        assert_eq!(store.create_folder("Work").err().as_deref(), missing);
        assert_eq!(store.delete_if_empty("plan").err().as_deref(), missing);
        assert_eq!(
            store.delete_folder_and_notes("Work").err().as_deref(),
            missing
        );
        let editor_missing = Err(EditorStoreError::Open(VAULT_ROOT_MISSING.to_owned()));
        assert_eq!(store.open_editor("other").map(|_| ()), editor_missing);
        // The open editor keeps its edit for when the folder is back, and a
        // host re-arming its save does not spin: the retry is pushed back.
        assert_eq!(editor.save_if_due().map(|_| ()), editor_missing);
        assert!(editor
            .save_delay()
            .is_some_and(|delay| delay > Duration::ZERO));
        assert_eq!(editor.close().map(|_| ()), editor_missing);
        assert!(editor.source_text().starts_with("edit "));
        assert!(!root.exists(), "adopted={adopted}");
    }
}
