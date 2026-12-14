//! `LocalNoteStore::apply_guarded`: a change never discards an attached editor's draft,
//! and a write whose bytes landed is reported as applied.
use futo_notes_editor::{DisplayOffset, DisplayRange, Revision};
use futo_notes_store::{GuardedChange, GuardedResult, LocalNoteStore, OnRefusal};

fn vault() -> (tempfile::TempDir, LocalNoteStore) {
    let root = tempfile::tempdir().unwrap();
    let store = LocalNoteStore::new(root.path().to_owned());
    store.create("", "note", "agent text").unwrap();
    (root, store)
}

fn at(offset: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(offset),
        end: DisplayOffset(offset),
    }
}

#[test]
fn a_note_with_an_attached_editor_is_neither_replaced_nor_deleted() {
    let (_root, store) = vault();
    let mut editor = store.open_editor("note").unwrap();
    editor.replace(Revision(0), at(10), " and a draft").unwrap();
    let changes = [
        GuardedChange::Replace {
            id: "note".into(),
            expected: "agent text".into(),
            content: "other".into(),
        },
        GuardedChange::Delete {
            id: "note".into(),
            expected: "agent text".into(),
        },
    ];
    let results = store.apply_guarded(&changes, OnRefusal::Skip).unwrap();
    for result in &results {
        assert!(
            matches!(result, GuardedResult::Refused { reason } if reason.contains("open in the editor")),
            "{result:?}"
        );
    }
    assert_eq!(store.read("note").unwrap(), "agent text");
    assert_eq!(editor.source_text(), "agent text and a draft");
    editor.checkpoint().unwrap();
    assert_eq!(store.read("note").unwrap(), "agent text and a draft");
}

#[cfg(unix)]
#[test]
fn a_replace_whose_bytes_landed_before_the_directory_sync_failed_is_applied() {
    let (_root, store) = vault();
    futo_notes_core::files::vault_fs::fail_directory_sync_on_call(1);
    let changes = [GuardedChange::Replace {
        id: "note".into(),
        expected: "agent text".into(),
        content: "new text".into(),
    }];
    let results = store.apply_guarded(&changes, OnRefusal::Stop).unwrap();
    let GuardedResult::Applied {
        mutation,
        prior,
        after,
        ..
    } = &results[0]
    else {
        panic!("{results:?}");
    };
    assert_eq!(prior.as_deref(), Some("agent text"));
    assert_eq!(after.as_deref(), Some("new text"));
    assert_eq!(mutation.upserted[0].note.id, "note");
    assert!(
        mutation
            .warnings
            .iter()
            .any(|w| w.contains("sync directory")),
        "{mutation:?}"
    );
    assert_eq!(store.read("note").unwrap(), "new text");
}
