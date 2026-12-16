use super::*;

/// A report as the shells write it (Android `crash-<ms>.json`, iOS
/// `crash-<ms>-<session>-<signal>.json`, desktop `crash-<ms>-rust-panic.json`):
/// the keys every writer puts in.
const CRASH_REPORT: &str = r#"{"error":"boom","stack":"at x","app_version":"2.0","platform":"android-native","device_info":"Pixel","timestamp":"2026-12-10T00:00:00Z","type":"native_crash","session_id":"abc"}"#;

#[test]
fn an_adopted_store_never_recreates_a_vanished_root() {
    let parent = TestRoot::new();
    let root = parent.0.join("Notes");
    let store = LocalNoteStore::adopted(root.clone());

    assert_eq!(store.bootstrap().err().as_deref(), Some(VAULT_ROOT_MISSING));
    assert_eq!(
        store.reset().err(),
        Some(ResetError::Failed(VAULT_ROOT_MISSING.to_owned()))
    );
    assert!(!root.exists());
}

#[test]
fn an_adopted_store_never_renames_text_files() {
    let root = TestRoot::new();
    fs::write(root.0.join("todo.txt"), "milk").unwrap();

    let result = LocalNoteStore::adopted(root.0.clone()).bootstrap().unwrap();

    assert_eq!(result.migrated, 0);
    assert_eq!(fs::read_to_string(root.0.join("todo.txt")).unwrap(), "milk");
    assert!(!root.0.join("todo.md").exists());
    assert!(!root.0.join(".txt-migration-done").exists());
}

/// One note an adopted folder's reset cannot remove stops none of the others:
/// the removable notes and the sync checkpoints still go, and the error says what
/// stayed.
#[test]
fn an_adopted_reset_continues_past_an_entry_it_cannot_remove() {
    use futo_notes_core::files::vault_fs::{allow_writes_in, refuse_writes_in};
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("a", "body", None).unwrap();
    store.write("Locked/stuck", "body", None).unwrap();
    store.write("z", "body", None).unwrap();
    fs::write(root.0.join(".e2ee-state.json"), "checkpoint").unwrap();
    let locked = root.0.join("Locked");
    refuse_writes_in(&locked);

    let result = store.reset();

    allow_writes_in(&locked);
    let Err(ResetError::Incomplete { notes_left, .. }) = result else {
        panic!("expected an incomplete reset, got {result:?}");
    };
    assert_eq!(notes_left, Some(1));
    assert!(!root.0.join("a.md").exists());
    assert!(!root.0.join("z.md").exists());
    assert!(!root.0.join(".e2ee-state.json").exists());
    assert!(root.0.join("Locked/stuck.md").exists());
}

#[test]
fn reset_of_an_adopted_folder_removes_only_notes_and_app_files() {
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("Projects/plan", "body", None).unwrap();
    store.write("Kept/note", "body", None).unwrap();
    fs::write(root.0.join("Kept/scan.pdf"), [1]).unwrap();
    fs::write(root.0.join("readme.txt"), "keep").unwrap();
    fs::create_dir(root.0.join(".other-app")).unwrap();
    fs::create_dir(root.0.join("Empty")).unwrap();
    fs::write(root.0.join(".e2ee-state.json"), "checkpoint").unwrap();
    fs::write(root.0.join(".app-state.json"), "legacy checkpoint").unwrap();
    let claim = format!(".sf-tomb-{}", "a".repeat(64));
    for name in [
        ".sf-wtmp-12-0",
        ".sf-wtmp-12-1700000000000-0",
        ".sf-bak-12-0",
        ".sf-bak-12-0.path",
        ".sf-bak-12-1700000000000-0",
        ".sf-bak-12-1700000000000-0.path",
        &claim,
        &format!("{claim}.path"),
        ".sf-research.pdf",
        ".sf-hop-12-0",
        ".sf-tmp-12-0",
        ".sf-wtmp-12-0.path",
        ".sf-bak-12-",
        ".sf-tomb-123.path",
    ] {
        fs::write(root.0.join(name), "file").unwrap();
    }
    fs::create_dir(root.0.join(".crashlogs")).unwrap();
    fs::write(
        root.0.join(".crashlogs/crash-1700000000000.json"),
        CRASH_REPORT,
    )
    .unwrap();
    futo_notes_core::files::rename_journal::save(
        &root.0,
        &futo_notes_core::files::rename_journal::Journal {
            scope: Some("collection".into()),
            ..Default::default()
        },
    )
    .unwrap();
    fs::create_dir(root.0.join(".local-renames")).unwrap();

    store.reset().unwrap();

    let mut left = fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    left.sort();
    assert_eq!(
        left,
        [
            ".crashlogs",
            ".local-renames",
            ".other-app",
            ".sf-bak-12-",
            ".sf-hop-12-0",
            ".sf-research.pdf",
            ".sf-tmp-12-0",
            ".sf-tomb-123.path",
            ".sf-wtmp-12-0.path",
            "Empty",
            "Kept",
            "Projects",
            "readme.txt"
        ]
    );
    assert_eq!(
        fs::read_dir(root.0.join("Kept"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>(),
        ["scan.pdf"]
    );
}

#[test]
fn reset_keeps_reserved_root_names_used_as_directories() {
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("note", "body", None).unwrap();
    fs::create_dir(root.0.join(".e2ee-state.json")).unwrap();
    fs::write(root.0.join(".e2ee-state.json/backup"), "keep").unwrap();

    store.reset().unwrap();

    assert!(!root.0.join("note.md").exists());
    assert!(root.0.join(".e2ee-state.json/backup").is_file());
}

#[test]
fn reset_keeps_nested_files_that_look_like_root_sync_claims() {
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("Nested/note", "body", None).unwrap();
    let name = format!(".sf-tomb-{}.path", "a".repeat(64));
    let nested = root.0.join("Nested").join(&name);
    let claimed = root.0.join(name);
    fs::write(&nested, "keep").unwrap();
    fs::write(&claimed, "remove").unwrap();

    store.reset().unwrap();

    assert!(nested.is_file());
    assert!(!claimed.exists());
}

#[test]
fn adopted_reset_drops_committed_rename_intents_and_scope_without_a_sync_client() {
    use futo_notes_core::files::rename_journal::{load, set_rename_scope};
    let root = TestRoot::new();
    set_rename_scope(&root.0, Some("collection")).unwrap();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("A", "original", None).unwrap();
    store.rename("A", "B").unwrap();
    assert_eq!(load(&root.0).unwrap().transactions.len(), 1);

    store.reset().unwrap();

    let journal = load(&root.0).unwrap();
    assert!(journal.transactions.is_empty());
    assert!(journal.scope.is_none());
    store.write("B", "unrelated", None).unwrap();
    set_rename_scope(&root.0, Some("collection")).unwrap();
    assert!(load(&root.0).unwrap().transactions.is_empty());
}

#[test]
fn reset_of_an_adopted_folder_preserves_crashlogs_and_untracked_rename_staging() {
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("note", "body", None).unwrap();
    let report = root.0.join(".crashlogs/crash-1.json");
    fs::create_dir(report.parent().unwrap()).unwrap();
    fs::write(&report, CRASH_REPORT).unwrap();
    fs::create_dir_all(root.0.join(".local-renames/9/folder")).unwrap();
    fs::write(root.0.join(".local-renames/9/folder/a.md"), "staged").unwrap();

    store.reset().unwrap();

    assert!(!root.0.join("note.md").exists());
    assert_eq!(fs::read_to_string(report).unwrap(), CRASH_REPORT);
    assert!(root.0.join(".local-renames/9/folder/a.md").exists());
}

/// A folder rename interrupted after its sources were staged parks the whole
/// folder under `.local-renames`: its notes and whatever else the user keeps in
/// it. Reset finishes the move first, then removes only the notes, as it does
/// for any other folder.
#[test]
fn reset_of_an_adopted_folder_keeps_the_files_of_an_interrupted_folder_rename() {
    use futo_notes_core::files::rename_journal::{
        save, Journal, Mapping, Moves, Phase, Transaction,
    };
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    fs::create_dir_all(root.0.join(".local-renames/1/folder")).unwrap();
    fs::write(root.0.join(".local-renames/1/folder/plan.md"), "body").unwrap();
    fs::write(root.0.join(".local-renames/1/folder/scan.pdf"), [1]).unwrap();
    save(
        &root.0,
        &Journal {
            next_id: 2,
            transactions: vec![Transaction {
                id: 1,
                phase: Phase::Staged,
                moves: Moves::Folder {
                    from: "Projects".into(),
                    to: "Archive".into(),
                },
                mappings: vec![Mapping {
                    from: "Projects/plan".into(),
                    to: "Archive/plan".into(),
                    object_id: None,
                    ended: false,
                }],
            }],
            ..Journal::default()
        },
    )
    .unwrap();

    store.reset().unwrap();

    assert!(!root.0.join("Archive/plan.md").exists());
    assert_eq!(fs::read(root.0.join("Archive/scan.pdf")).unwrap(), [1]);
}

#[test]
fn an_adopted_root_under_an_ancestor_replaced_by_a_file_is_missing() {
    let parent = TestRoot::new();
    let ancestor = parent.0.join("card");
    fs::create_dir(&ancestor).unwrap();
    let root = ancestor.join("Notes");
    fs::create_dir(&root).unwrap();
    let store = LocalNoteStore::adopted(root);
    fs::remove_dir(ancestor.join("Notes")).unwrap();
    fs::remove_dir(&ancestor).unwrap();
    fs::write(&ancestor, "not a folder").unwrap();

    assert_eq!(
        store.require_root().err().as_deref(),
        Some(VAULT_ROOT_MISSING)
    );
}

/// A journal the store cannot settle (a format it does not know) may be
/// guarding a parked folder: reset stops, with nothing removed.
#[test]
fn reset_of_an_adopted_folder_stops_at_a_rename_journal_it_cannot_settle() {
    let root = TestRoot::new();
    let store = LocalNoteStore::adopted(root.0.clone());
    store.write("note", "body", None).unwrap();
    fs::write(root.0.join(".local-renames.json"), r#"{"version":99}"#).unwrap();
    fs::create_dir_all(root.0.join(".local-renames/3/folder")).unwrap();
    fs::write(root.0.join(".local-renames/3/folder/scan.pdf"), [1]).unwrap();

    assert!(store.reset().is_err());

    assert!(root.0.join("note.md").exists());
    assert!(root.0.join(".local-renames.json").exists());
    assert!(root.0.join(".local-renames/3/folder/scan.pdf").exists());
}
