use super::*;

#[test]
fn bootstrap_recovers_parked_notes_inside_interrupted_folder_moves() {
    for (cut, folder) in [("stage", "before"), ("move .local-renames", "after")] {
        let root = TestRoot::new();
        let store = scoped(&root);
        store.write("before/note", "body", None).unwrap();
        let image = crash_image(&root, cut, || {
            store.rename_folder("before", "after").unwrap();
        });
        let staged = image.0.join(".local-renames/1/folder");
        fs::write(staged.join(".sf-bak-1-1-1"), "[[before/note]]").unwrap();
        fs::write(staged.join(".sf-bak-1-1-1.path"), "Parked.md").unwrap();

        let reopened = LocalNoteStore::new(image.0.clone());
        let snapshot = reopened.bootstrap().unwrap().snapshot;

        let recovered = format!("{folder}/Parked");
        assert!(
            snapshot.notes.iter().any(|note| note.id == recovered),
            "{cut}"
        );
        assert_eq!(
            reopened.read(&recovered).unwrap(),
            format!("[[{folder}/note]]"),
            "{cut}"
        );
    }
}

#[test]
fn bootstrap_consumes_a_parked_write_before_resweeping_the_placed_folder() {
    let root = TestRoot::new();
    let store = scoped(&root);
    store.write("before/note", "current body", None).unwrap();
    let image = crash_image(&root, "commit", || {
        store.rename_folder("before", "after").unwrap();
    });
    let placed = image.0.join("after");
    fs::write(placed.join(".sf-bak-1-1-1"), "[[before/note]]").unwrap();
    fs::write(placed.join(".sf-bak-1-1-1.path"), "note.md").unwrap();

    let reopened = LocalNoteStore::new(image.0.clone());
    let bootstrapped = reopened.bootstrap().unwrap();

    assert!(
        bootstrapped.warnings.is_empty(),
        "{:?}",
        bootstrapped.warnings
    );
    assert_eq!(
        reopened.read("after/note (recovered)").unwrap(),
        "[[after/note]]"
    );
    assert_eq!(bootstrapped.snapshot.notes.len(), 2);
}
