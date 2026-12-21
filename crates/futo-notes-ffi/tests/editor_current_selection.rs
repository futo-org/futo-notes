mod support;
use futo_notes_ffi::{
    EditorAffinity, EditorByteRange, EditorSessionError, EditorUtf16Range, NoteStore,
};
use support::{path_string, TempTree};

#[test]
fn current_selection_after_unchanged_commit_keeps_display_bytes_and_affinity() {
    let tree = TempTree::new();
    std::fs::create_dir_all(tree.path("vault")).unwrap();
    let store = NoteStore::new(path_string(&tree.path("vault")));
    store
        .create_note("input".into(), "".into(), "😀 alpha beta gamma".into())
        .unwrap();
    let session = store.open_editor("input".into()).unwrap();
    let selected = session
        .select_utf16(0, EditorUtf16Range { start: 11, end: 11 })
        .unwrap();
    assert_eq!(selected.selection, EditorByteRange { start: 13, end: 13 });
    session
        .select_with_affinity(0, selected.selection, EditorAffinity::Forward)
        .unwrap();
    session
        .compose_utf16(
            0,
            EditorUtf16Range { start: 9, end: 13 },
            "beta".encode_utf16().collect(),
        )
        .unwrap();
    assert!(session.commit_composition_utf16(0, None).unwrap().is_none());
    let current = session.current_selection().unwrap();
    assert_eq!(current.revision, selected.revision);
    assert_eq!(current.selection, selected.selection);
    assert_eq!(current.affinity, EditorAffinity::Forward);
    assert_eq!(current.selected_block, selected.selected_block);
    assert_eq!(current.writes_language, selected.writes_language);
    assert_eq!(current.writes_delimiter_row, selected.writes_delimiter_row);
    assert_eq!(
        session.current_selection().unwrap().affinity,
        current.affinity
    );
    session.detach().unwrap();
    assert!(matches!(
        session.current_selection(),
        Err(EditorSessionError::Unavailable)
    ));
}
