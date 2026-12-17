use super::*;
use crate::editor_session::EditorStoreError;
use futo_notes_core::files::folder_owner::{
    check_folder_reaching, claim_folder, OWNER_MARKER_FILE,
};
use futo_notes_editor::{DisplayOffset, DisplayRange, Revision};

const DEV: &str = "com.futo.notes.dev";
const PROD: &str = "com.futo.notes";

/// The guard a development shell installs: the owner rule, read as far as asked.
fn dev_guard() -> Arc<OwnerGuard> {
    Arc::new(|root: &Path, reach| {
        check_folder_reaching(DEV, root, false, reach)
            .map_err(|refusal| refusal.reason().to_owned())
    })
}

fn make_production_owned(folder: &Path) {
    fs::write(folder.join(OWNER_MARKER_FILE), format!("{PROD}\n")).unwrap();
}

fn insert_at_start(editor: &mut crate::StoreEditorSession<'_>, text: &str) {
    editor
        .replace(
            Revision(0),
            DisplayRange {
                start: DisplayOffset(0),
                end: DisplayOffset(0),
            },
            text,
        )
        .unwrap();
}

#[test]
fn a_reset_asks_the_guard_first_and_a_production_owned_root_loses_nothing() {
    for adopted in [false, true] {
        let root = TestRoot::new();
        let store = if adopted {
            LocalNoteStore::adopted(root.0.clone())
        } else {
            LocalNoteStore::new(root.0.clone())
        };
        store.set_owner_guard(dev_guard());
        store.write("plan", "real notes", None).unwrap();
        // The folder at this path became a production install's since open.
        make_production_owned(&root.0);

        let result = store.reset();
        assert!(
            matches!(&result, Err(ResetError::Refused(reason)) if reason.contains("production install")),
            "adopted={adopted}: {result:?}"
        );
        assert_eq!(
            fs::read_to_string(root.0.join("plan.md")).unwrap(),
            "real notes",
            "adopted={adopted}"
        );
    }
}

/// The full-vault reset clears dot-folders too, so a production vault under one
/// refuses it; an adopted reset never enters them, and the visible walk does not
/// look there either.
#[test]
fn the_unrestricted_reset_refuses_a_production_vault_in_a_hidden_folder() {
    let root = TestRoot::new();
    let hidden = root.0.join(".private").join("Notes");
    fs::create_dir_all(&hidden).unwrap();
    claim_folder(PROD, &hidden).unwrap();
    fs::write(hidden.join("real.md"), "real").unwrap();

    let full = LocalNoteStore::new(root.0.clone());
    full.set_owner_guard(dev_guard());
    assert!(matches!(full.reset(), Err(ResetError::Refused(_))));
    assert_eq!(fs::read_to_string(hidden.join("real.md")).unwrap(), "real");

    // Unmarked sync state in a hidden descendant is refused the same way.
    fs::remove_file(hidden.join(OWNER_MARKER_FILE)).unwrap();
    fs::write(hidden.join(".e2ee-state.json"), "{}").unwrap();
    assert!(matches!(full.reset(), Err(ResetError::Refused(_))));
    assert_eq!(fs::read_to_string(hidden.join("real.md")).unwrap(), "real");

    // No guard (a production build): the reset runs as before.
    let unguarded = LocalNoteStore::new(root.0.clone());
    unguarded.reset().unwrap();
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

/// Every file under `folder`, dot-files and dot-folders included, with its bytes.
fn every_file(folder: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    files
}

/// The shell asks `check_reset` before it pauses or disconnects sync (2.0.8 QA:
/// the disconnect had already deleted sync state from a folder the wipe then
/// refused). It reads as far as the reset would, refuses as the reset would,
/// and writes nothing; a production build's store (no guard) is never refused.
#[test]
fn a_reset_check_refuses_what_the_reset_refuses_and_writes_nothing() {
    for adopted in [false, true] {
        let root = TestRoot::new();
        let open = |root: &TestRoot| {
            if adopted {
                LocalNoteStore::adopted(root.0.clone())
            } else {
                LocalNoteStore::new(root.0.clone())
            }
        };
        let store = open(&root);
        store.set_owner_guard(dev_guard());
        store.write("plan", "real notes", None).unwrap();
        // The dev build's own folder, synced.
        claim_folder(DEV, &root.0).unwrap();
        let dev_mark = fs::read(root.0.join(OWNER_MARKER_FILE)).unwrap();
        fs::write(root.0.join(".e2ee-state.json"), "{\"vault\":1}").unwrap();
        fs::write(root.0.join(".local-renames.json"), "[]").unwrap();
        let hidden = root.0.join(".private").join("Notes");
        fs::create_dir_all(&hidden).unwrap();
        claim_folder(PROD, &hidden).unwrap();
        fs::write(hidden.join("real.md"), "real").unwrap();
        let before = every_file(&root.0);

        // A production vault under a dot-folder is in the way of the full-vault
        // reset only: the adopted one never enters dot-folders.
        if adopted {
            assert_eq!(store.check_reset(), Ok(()), "adopted");
        } else {
            assert!(matches!(store.check_reset(), Err(ResetError::Refused(_))));
            assert!(matches!(store.reset(), Err(ResetError::Refused(_))));
        }
        // A production mark at the root refuses both.
        make_production_owned(&root.0);
        let before_root_mark = every_file(&root.0);
        let checked = store.check_reset();
        assert!(
            matches!(&checked, Err(ResetError::Refused(reason)) if reason.contains("production install")),
            "adopted={adopted}: {checked:?}"
        );
        assert!(matches!(store.reset(), Err(ResetError::Refused(_))));
        assert_eq!(every_file(&root.0), before_root_mark, "adopted={adopted}");
        fs::write(root.0.join(OWNER_MARKER_FILE), dev_mark).unwrap();
        assert_eq!(every_file(&root.0), before, "adopted={adopted}");

        assert_eq!(
            open(&root).check_reset(),
            Ok(()),
            "no guard, adopted={adopted}"
        );
    }
}

#[test]
fn an_editor_save_is_refused_when_the_root_became_production_owned_and_the_draft_stays() {
    let root = TestRoot::new();
    let store = store(&root);
    store.set_owner_guard(dev_guard());
    store.write("plan", "original", None).unwrap();
    let mut editor = store.open_editor("plan").unwrap();
    insert_at_start(&mut editor, "edit ");
    assert_eq!(editor.save_delay().is_some(), true);

    // The same note exists in the production folder now at this path.
    make_production_owned(&root.0);

    let refused = editor.checkpoint().map(|_| ());
    assert!(
        matches!(&refused, Err(EditorStoreError::Checkpoint(reason)) if reason.contains("production install")),
        "{refused:?}"
    );
    assert!(matches!(
        editor.save_if_due(),
        Err(EditorStoreError::Checkpoint(_))
    ));
    assert!(matches!(
        editor.close(),
        Err(EditorStoreError::Checkpoint(_))
    ));
    assert!(matches!(
        editor.rename_title("renamed"),
        Err(EditorStoreError::Checkpoint(_))
    ));
    // Nothing was written, the draft is still in memory, and the save is
    // pushed back rather than spinning.
    assert_eq!(
        fs::read_to_string(root.0.join("plan.md")).unwrap(),
        "original"
    );
    assert!(!root.0.join("renamed.md").exists());
    assert!(editor.source_text().starts_with("edit "));
    assert!(editor
        .save_delay()
        .is_some_and(|delay| delay > Duration::ZERO));

    // The folder is the user's again (the mark is gone): the same session saves.
    fs::remove_file(root.0.join(OWNER_MARKER_FILE)).unwrap();
    editor.checkpoint().unwrap();
    assert_eq!(
        fs::read_to_string(root.0.join("plan.md")).unwrap(),
        "edit original"
    );
}

#[test]
fn a_store_with_no_guard_saves_into_any_folder() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("plan", "original", None).unwrap();
    let mut editor = store.open_editor("plan").unwrap();
    insert_at_start(&mut editor, "edit ");
    make_production_owned(&root.0);
    editor.checkpoint().unwrap();
    assert_eq!(
        fs::read_to_string(root.0.join("plan.md")).unwrap(),
        "edit original"
    );
}
