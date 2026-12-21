mod support;
use futo_notes_ffi::{EditorByteRange, EditorSessionError, EditorUtf16Range, NoteStore};
use support::{path_string, TempTree};

#[test]
fn native_composition_selection_uses_provisional_utf16_and_commits_in_display_bytes() {
    let tree = TempTree::new();
    std::fs::create_dir_all(tree.path("vault")).unwrap();
    let store = NoteStore::new(path_string(&tree.path("vault")));
    store
        .create_note("input".into(), "".into(), "x tail".into())
        .unwrap();
    let session = store.open_editor("input".into()).unwrap();
    assert!(matches!(
        session.select_in_composition_utf16(0, EditorUtf16Range { start: 0, end: 0 }),
        Err(EditorSessionError::InvalidRange)
    ));
    session
        .compose_utf16(
            0,
            EditorUtf16Range { start: 0, end: 1 },
            "**😀abc**".encode_utf16().collect(),
        )
        .unwrap();
    assert!(matches!(
        session.select_in_composition_utf16(0, EditorUtf16Range { start: 3, end: 3 }),
        Err(EditorSessionError::InvalidRange)
    ));
    assert!(matches!(
        session.select_in_composition_utf16(1, EditorUtf16Range { start: 5, end: 5 }),
        Err(EditorSessionError::StaleRevision { .. })
    ));
    session
        .select_in_composition_utf16(0, EditorUtf16Range { start: 5, end: 5 })
        .unwrap();
    assert_eq!(session.revision().unwrap(), 0);
    let change = session.commit_composition_utf16(0, None).unwrap().unwrap();
    assert_eq!(change.selection, EditorByteRange { start: 5, end: 5 });
    assert_eq!(
        session.current_selection().unwrap().selection,
        change.selection
    );
    session.undo(change.revision).unwrap().unwrap();
    assert!(session.undo(session.revision().unwrap()).unwrap().is_none());
}

#[test]
fn native_unchanged_mark_adopts_its_provisional_selection_without_a_revision_or_history_step() {
    let tree = TempTree::new();
    std::fs::create_dir_all(tree.path("vault")).unwrap();
    let store = NoteStore::new(path_string(&tree.path("vault")));
    store
        .create_note("input".into(), "".into(), "alpha beta gamma".into())
        .unwrap();
    let session = store.open_editor("input".into()).unwrap();
    session
        .select_utf16(0, EditorUtf16Range { start: 8, end: 8 })
        .unwrap();
    session
        .compose_utf16(
            0,
            EditorUtf16Range { start: 6, end: 10 },
            "beta".encode_utf16().collect(),
        )
        .unwrap();
    session
        .select_in_composition_utf16(0, EditorUtf16Range { start: 7, end: 7 })
        .unwrap();
    assert!(session.commit_composition_utf16(0, None).unwrap().is_none());
    let selection = session.current_selection().unwrap();
    assert_eq!(selection.selection, EditorByteRange { start: 7, end: 7 });
    assert_eq!(selection.revision, 0);
    assert!(session.undo(0).unwrap().is_none());
}
