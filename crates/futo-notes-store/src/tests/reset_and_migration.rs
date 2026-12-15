use super::*;

#[test]
fn reset_removes_every_vault_entry_but_never_the_vault_directory() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("note", "body", None).unwrap();
    fs::write(root.0.join("image.png"), [1, 2, 3]).unwrap();
    fs::write(root.0.join(".app-state"), "state").unwrap();
    store.reset().unwrap();
    assert!(root.0.is_dir());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

/// Issue #32: a folder the reset cannot empty stops nothing else. Every other
/// entry goes, search is rebuilt from what survived, and the error says the
/// reset is incomplete, counting the notes left.
#[test]
fn a_reset_that_cannot_remove_one_folder_removes_the_rest_and_rebuilds_search() {
    use futo_notes_core::files::vault_fs::{allow_writes_in, refuse_writes_in};
    let root = TestRoot::new();
    let index = TestRoot::new();
    let store = store(&root);
    store
        .start_search(index.0.clone(), Arc::new(|_| {}))
        .unwrap();
    for id in ["a", "b", "m", "y", "z", "Work/plan"] {
        store.write(id, "qqgone body", None).unwrap();
    }
    store.write("Locked/survivor", "qqkept body", None).unwrap();
    store.write("Locked/second", "qqkept body", None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while store.search("qqgone", Some(10)).unwrap().len() < 6 {
        assert!(Instant::now() < deadline, "notes never reached search");
        std::thread::sleep(Duration::from_millis(25));
    }
    let locked = root.0.join("Locked");
    refuse_writes_in(&locked);

    let result = store.reset();

    allow_writes_in(&locked);
    let Err(ResetError::Incomplete { notes_left, .. }) = result else {
        panic!("expected an incomplete reset, got {result:?}");
    };
    assert_eq!(notes_left, Some(2));
    let left: Vec<_> = fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["Locked"]);
    let mut survivors = ids_in_order(&store);
    survivors.sort();
    assert_eq!(survivors, ["Locked/second", "Locked/survivor"]);
    loop {
        let kept = store.search("qqkept", Some(10)).unwrap();
        let gone = store.search("qqgone", Some(10)).unwrap();
        if gone.is_empty() && kept.iter().any(|hit| hit.note_id == "Locked/survivor") {
            break;
        }
        assert!(
            Instant::now() < deadline + Duration::from_secs(10),
            "search did not converge on what survived: kept {kept:?}, gone {gone:?}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A folder the reset cannot list hides how many notes it holds: the count
/// is unknown, never an undercount. Needs a host that honours permissions,
/// which the root Linux CI does not.
#[cfg(unix)]
#[test]
fn a_reset_that_cannot_list_a_folder_does_not_count_the_notes_left() {
    use std::os::unix::fs::PermissionsExt;
    let root = TestRoot::new();
    let store = store(&root);
    store.write("gone", "body", None).unwrap();
    store.write("Hidden/kept", "body", None).unwrap();
    let hidden = root.0.join("Hidden");
    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&hidden).is_ok() {
        fs::set_permissions(&hidden, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: this host lists a folder with no permissions (root)");
        return;
    }

    let result = store.reset();

    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o755)).unwrap();
    let Err(ResetError::Incomplete { notes_left, .. }) = result else {
        panic!("expected an incomplete reset, got {result:?}");
    };
    assert_eq!(notes_left, None);
    assert!(!root.0.join("gone.md").exists());
}

#[test]
fn reset_ends_editor_attachments_so_no_draft_is_written_back() {
    use futo_notes_editor::{DisplayOffset, DisplayRange, Revision};
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "plain", "ab").unwrap();
    let mut editor = store.open_editor("plain").unwrap();
    let end = DisplayRange {
        start: DisplayOffset(2),
        end: DisplayOffset(2),
    };
    editor.replace(Revision(0), end, " draft").unwrap();

    store.reset().unwrap();

    // Without the reset ending it, the close's save recreated the note (M4).
    editor.close().unwrap();
    assert_eq!(store.read_existing("plain").unwrap(), None);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    // The lease is released: the id can be attached again once it exists.
    store.create("", "plain", "fresh").unwrap();
    drop(store.open_editor("plain").unwrap());
}

#[test]
fn vault_migration_copies_every_entry_and_deletes_source_only_after_finalize() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    store.write("Folder/note", "body", None).unwrap();
    fs::write(source.0.join("image.png"), [1, 2, 3]).unwrap();
    fs::write(source.0.join(".e2ee-state.json"), "checkpoint").unwrap();

    let outcome = store.stage_vault_migration(&destination.0, true).unwrap();

    assert_eq!(outcome.status, VaultMigrationStatus::Migrated);
    assert_eq!(
        fs::read_to_string(destination.0.join("Folder/note.md")).unwrap(),
        "body"
    );
    assert_eq!(
        fs::read(destination.0.join("image.png")).unwrap(),
        [1, 2, 3]
    );
    assert_eq!(
        fs::read_to_string(destination.0.join(".e2ee-state.json")).unwrap(),
        "checkpoint"
    );
    assert!(source.0.join("Folder/note.md").exists());

    assert_eq!(
        store
            .finalize_vault_migration(&destination.0, true, true)
            .unwrap(),
        VaultMigrationFinalization::Finalized
    );
    assert!(!source.0.exists());
}

#[test]
fn bootstrap_of_an_adopted_vault_copy_leaves_text_exports_alone() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let adopted = LocalNoteStore::adopted(source.0.clone());
    adopted.write("Note", "markdown", None).unwrap();
    fs::write(source.0.join("Export.txt"), "export").unwrap();

    adopted.stage_vault_migration(&destination.0, true).unwrap();
    assert_eq!(
        adopted
            .finalize_vault_migration(&destination.0, false, true)
            .unwrap(),
        VaultMigrationFinalization::SourceRetained
    );
    let result = store(&destination).bootstrap().unwrap();

    assert_eq!(result.migrated, 0);
    assert_eq!(
        fs::read_to_string(destination.0.join("Export.txt")).unwrap(),
        "export"
    );
    assert!(!destination.0.join("Export.md").exists());
    assert!(!source.0.join(".txt-migration-done").exists());
}

#[test]
fn vault_migration_refuses_a_different_destination_without_changing_either_vault() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    store.write("note", "source", None).unwrap();
    fs::write(destination.0.join("note.md"), "destination").unwrap();

    assert!(store.stage_vault_migration(&destination.0, true).is_err());

    assert_eq!(store.read("note").unwrap(), "source");
    assert_eq!(
        fs::read_to_string(destination.0.join("note.md")).unwrap(),
        "destination"
    );
}

#[test]
fn vault_migration_finalize_refuses_to_delete_a_changed_source() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    store.write("note", "source", None).unwrap();
    store.stage_vault_migration(&destination.0, true).unwrap();
    store.write("late", "new edit", None).unwrap();

    assert_eq!(
        store
            .finalize_vault_migration(&destination.0, true, true)
            .unwrap(),
        VaultMigrationFinalization::DestinationChanged
    );
    assert!(source.0.exists());
    assert_eq!(store.read("late").unwrap(), "new edit");
}

#[cfg(unix)]
#[test]
fn vault_migration_finalize_does_not_treat_an_uninspectable_source_as_absent() {
    use std::os::unix::fs::symlink;

    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    store.write("note", "source", None).unwrap();
    store.stage_vault_migration(&destination.0, true).unwrap();

    fs::remove_dir_all(&source.0).unwrap();
    symlink(&source.0, &source.0).unwrap();
    fs::write(destination.0.join("note.md"), "changed destination").unwrap();

    let error = store
        .finalize_vault_migration(&destination.0, true, true)
        .unwrap_err();

    assert!(error.contains("unable to inspect the current notes folder"));
    assert_eq!(
        fs::read_to_string(destination.0.join("note.md")).unwrap(),
        "changed destination"
    );
}

#[test]
fn vault_migration_retains_a_shared_source_that_external_writers_can_reach() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    store.write("note", "source", None).unwrap();
    store.stage_vault_migration(&destination.0, true).unwrap();

    assert_eq!(
        store
            .finalize_vault_migration(&destination.0, false, true)
            .unwrap(),
        VaultMigrationFinalization::SourceRetained
    );
    assert_eq!(store.read("note").unwrap(), "source");
}

#[test]
fn vault_migration_retains_an_empty_shared_source() {
    let source = TestRoot::new();
    let destination = source.0.with_extension("new-shared-location");
    let store = store(&source);

    let outcome = store.stage_vault_migration(&destination, true).unwrap();

    assert_eq!(outcome.status, VaultMigrationStatus::EmptySource);
    assert_eq!(
        store
            .finalize_vault_migration(&destination, false, true)
            .unwrap(),
        VaultMigrationFinalization::SourceRetained
    );
    assert!(source.0.is_dir());
}

#[test]
fn empty_vault_migration_does_not_require_a_destination_to_finalize() {
    let source = TestRoot::new();
    let destination = source.0.with_extension("new-location");
    let store = store(&source);

    let outcome = store.stage_vault_migration(&destination, true).unwrap();

    assert_eq!(outcome.status, VaultMigrationStatus::EmptySource);
    assert!(!destination.exists());
    assert_eq!(
        store
            .finalize_vault_migration(&destination, true, true)
            .unwrap(),
        VaultMigrationFinalization::Finalized
    );
    assert!(!source.0.exists());
}

#[test]
fn empty_vault_migration_refuses_an_unrelated_nonempty_destination() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let store = store(&source);
    fs::write(destination.0.join("unrelated.md"), "keep me").unwrap();

    assert!(store.stage_vault_migration(&destination.0, true).is_err());

    assert!(source.0.exists());
    assert_eq!(
        fs::read_to_string(destination.0.join("unrelated.md")).unwrap(),
        "keep me"
    );
}
