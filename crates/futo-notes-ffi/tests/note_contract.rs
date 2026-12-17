use std::fs;

use futo_notes_ffi::{
    make_preview, make_rich_preview, vault_image_path, NoteBootstrap, NoteError, NoteSnapshot,
    NoteSortKey, NoteSortOrder, NoteStore, RenamePair, SortDirection,
};

#[path = "note_contract/flush_draft.rs"]
mod flush_draft;
mod support;
#[path = "note_contract/wire_shape.rs"]
mod wire_shape;

use support::{path_string, TempTree};

fn default_sort_order() -> NoteSortOrder {
    NoteSortOrder {
        key: NoteSortKey::LastModified,
        direction: SortDirection::Descending,
    }
}

#[test]
fn note_store_projects_complete_workflow_results() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    let index_root = temp.path("index");
    let store = NoteStore::new(path_string(&notes_root));

    assert!(!notes_root.exists(), "construction must not perform I/O");

    fs::create_dir_all(&notes_root).unwrap();
    let alpha_content = "# Alpha\nBody #Tag [[Beta]]";
    fs::write(notes_root.join("alpha.md"), alpha_content).unwrap();

    let NoteBootstrap {
        snapshot,
        seeded,
        migrated,
        warnings: _,
    } = store
        .bootstrap(path_string(&index_root), default_sort_order())
        .unwrap();
    assert_eq!(seeded, 0);
    assert_eq!(migrated, 0);
    let alpha = snapshot
        .notes
        .iter()
        .find(|note| note.id == "alpha")
        .unwrap();
    assert_eq!(alpha.title, "alpha");
    assert_eq!(alpha.folder, "");
    assert_eq!(alpha.preview, make_preview(alpha_content.to_owned()));
    assert_eq!(
        alpha.rich_preview,
        make_rich_preview(alpha_content.to_owned())
    );
    assert_eq!(alpha.tags, vec!["tag"]);

    let folder_created = store.create_folder("Projects/Nested".to_owned()).unwrap();
    assert_eq!(folder_created.folders, ["Projects", "Projects/Nested"]);
    let created = store
        .create_note(
            "Beta".to_owned(),
            "Projects".to_owned(),
            "version one".to_owned(),
        )
        .unwrap();
    assert_eq!(created.upserted.len(), 1);
    assert_eq!(created.upserted[0].note.id, "Projects/Beta");
    assert_eq!(created.final_id.as_deref(), Some("Projects/Beta"));
    assert!(created.removed.is_empty());
    assert_eq!(created.folders, ["Projects", "Projects/Nested"]);
    assert!(created.warnings.is_empty());
    assert!(store.exists("Projects/Beta".to_owned()));
    assert_eq!(
        store.read("Projects/Beta".to_owned()).unwrap(),
        "version one"
    );

    let written = store
        .write("Projects/Beta".to_owned(), "version two".to_owned())
        .unwrap();
    assert_eq!(written.upserted[0].note.id, "Projects/Beta");
    assert_eq!(written.final_id.as_deref(), Some("Projects/Beta"));

    // write_if_unchanged/create_if_absent are deliberately NOT exposed on this
    // FFI facade (ADR-0001) — their store-level behavior is covered by
    // futo-notes-store's own tests. Re-create the note through the exported
    // create_note verb before continuing the workflow.
    let deleted = store.delete("Projects/Beta".to_owned()).unwrap();
    assert_eq!(deleted.removed, vec!["Projects/Beta"]);
    assert!(!store.exists("Projects/Beta".to_owned()));

    let recreated = store
        .create_note(
            "Beta".to_owned(),
            "Projects".to_owned(),
            "restored".to_owned(),
        )
        .unwrap();
    assert_eq!(recreated.upserted[0].note.id, "Projects/Beta");
    assert_eq!(store.read("Projects/Beta".to_owned()).unwrap(), "restored");

    let renamed = store
        .rename("Projects/Beta".to_owned(), "Projects/Gamma".to_owned())
        .unwrap();
    assert_eq!(renamed.removed, ["Projects/Beta"]);
    assert_eq!(renamed.final_id.as_deref(), Some("Projects/Gamma"));

    let moved = store
        .move_note("Projects/Gamma".to_owned(), "Projects/Nested".to_owned())
        .unwrap();
    assert_eq!(moved.removed, ["Projects/Gamma"]);
    assert_eq!(moved.final_id.as_deref(), Some("Projects/Nested/Gamma"));

    let folder_renamed = store
        .rename_folder("Projects/Nested".to_owned(), "Archive".to_owned())
        .unwrap();
    assert_eq!(folder_renamed.removed, ["Projects/Nested/Gamma"]);
    assert_eq!(folder_renamed.folders, ["Archive", "Projects"]);

    store
        .create_folder("Destination/Archive".to_owned())
        .unwrap();
    let folder_moved = store
        .move_folder("Archive".to_owned(), "Destination".to_owned())
        .unwrap();
    assert_eq!(
        folder_moved.final_folder.as_deref(),
        Some("Destination/Archive-2")
    );
    assert_eq!(folder_moved.removed, ["Archive/Gamma"]);
    assert_eq!(
        folder_moved.folders,
        [
            "Destination",
            "Destination/Archive",
            "Destination/Archive-2",
            "Projects"
        ]
    );

    let folder_deleted = store
        .delete_folder("Destination/Archive-2".to_owned())
        .unwrap();
    assert_eq!(folder_deleted.removed, ["Destination/Archive-2/Gamma"]);
    assert_eq!(
        folder_deleted.folders,
        ["Destination", "Destination/Archive", "Projects"]
    );
    assert!(store.exists("Destination/Gamma".to_owned()));

    let missing_delete = store.delete("missing".to_owned()).unwrap();
    assert!(missing_delete.upserted.is_empty());
    assert!(missing_delete.removed.is_empty());
    assert_eq!(
        missing_delete.folders,
        ["Destination", "Destination/Archive", "Projects"]
    );

    store.reset().unwrap();
    let after_reset = store.scan().unwrap();
    assert!(after_reset.notes.is_empty());
    assert!(after_reset.folders.is_empty());
    assert!(notes_root.is_dir(), "reset must preserve the vault root");
}

// RC-71: the editor's own title rename rewrites the note's self-link after the
// editor saved its draft. The mutation must carry the bytes the relink left
// (and name the note in `relinked`), or the shell keeps the pre-relink draft as
// its baseline and its next save parks a conflict copy with no real conflict.
#[test]
fn a_self_link_rename_carries_the_relinked_body_to_the_shell() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    fs::create_dir_all(&notes_root).unwrap();
    let store = NoteStore::new(path_string(&notes_root));
    store
        .write("Diary".to_owned(), "back to [[Diary]]".to_owned())
        .unwrap();
    store
        .write("Hub".to_owned(), "see [[Diary]]".to_owned())
        .unwrap();
    store
        .write("Plain".to_owned(), "no links".to_owned())
        .unwrap();

    // The draft carries a new word; the rename relinks the draft's own link.
    let retitled = store
        .save_draft_as(
            "Diary".to_owned(),
            "Journal".to_owned(),
            "back to [[Diary]]".to_owned(),
            "back to [[Diary]] today".to_owned(),
        )
        .unwrap();
    assert_eq!(retitled.final_id.as_deref(), Some("Journal"));
    assert_eq!(retitled.relinked, vec!["Hub", "Journal"]);
    assert_eq!(
        retitled.final_body.as_deref(),
        Some("back to [[Journal]] today")
    );
    assert_eq!(
        store.read("Journal".to_owned()).unwrap(),
        "back to [[Journal]] today"
    );

    // A plain rename of the same shape carries it too.
    store
        .write("Loop".to_owned(), "[[Loop]]".to_owned())
        .unwrap();
    let renamed = store.rename("Loop".to_owned(), "Ring".to_owned()).unwrap();
    assert_eq!(renamed.final_body.as_deref(), Some("[[Ring]]"));

    // Nothing rewritten: no body is shipped (other notes' bodies never cross).
    let plain = store
        .rename("Plain".to_owned(), "Plainer".to_owned())
        .unwrap();
    assert!(plain.relinked.is_empty());
    assert_eq!(plain.final_body, None);
    // Another note's body is reported by id only: a rename whose relink
    // rewrote a BACKLINKER, not the renamed note, ships no body.
    store
        .write("Target".to_owned(), "no self link".to_owned())
        .unwrap();
    store
        .write("Fan".to_owned(), "see [[Target]]".to_owned())
        .unwrap();
    let other = store
        .rename("Target".to_owned(), "Target2".to_owned())
        .unwrap();
    assert_eq!(other.relinked, vec!["Fan"]);
    assert_eq!(other.final_body, None);
}

#[test]
fn note_store_reads_existing_notes_without_collapsing_empty_and_missing() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    fs::create_dir_all(&notes_root).unwrap();
    fs::write(notes_root.join("Empty.md"), "").unwrap();
    let store = NoteStore::new(path_string(&notes_root));

    assert_eq!(
        store.read_if_exists("Empty".to_owned()).unwrap(),
        Some(String::new())
    );
    assert_eq!(store.read_if_exists("Missing".to_owned()).unwrap(), None);
    assert!(matches!(
        store.read_if_exists("../outside".to_owned()),
        Err(NoteError::Io(_))
    ));
}

#[test]
fn a_vanished_notes_folder_reaches_the_shell_as_its_own_error() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    fs::create_dir_all(&notes_root).unwrap();
    let store = NoteStore::new(path_string(&notes_root));
    fs::remove_dir_all(&notes_root).unwrap();

    assert!(matches!(store.scan(), Err(NoteError::VaultRootMissing)));
    assert!(matches!(
        store.read("Plan".to_owned()),
        Err(NoteError::VaultRootMissing)
    ));
}

#[test]
fn note_store_projects_reported_external_changes_as_one_mutation() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    fs::create_dir_all(&notes_root).unwrap();
    fs::write(notes_root.join("old.md"), "old body").unwrap();
    let store = NoteStore::new(path_string(&notes_root));
    let before = store.scan().unwrap();

    fs::rename(notes_root.join("old.md"), notes_root.join("new.md")).unwrap();
    fs::write(notes_root.join("created.md"), "# Fresh").unwrap();
    let mutation = store
        .refresh_external_changes(
            vec!["created".to_owned()],
            Vec::new(),
            vec![RenamePair {
                from_id: "old".to_owned(),
                to_id: "new".to_owned(),
            }],
        )
        .unwrap();

    assert_eq!(mutation.removed, ["old"]);
    assert_eq!(
        mutation
            .upserted
            .iter()
            .map(|entry| entry.note.id.as_str())
            .collect::<Vec<_>>(),
        ["created", "new"]
    );
    let mut projected = before
        .notes
        .into_iter()
        .filter(|note| !mutation.removed.contains(&note.id))
        .map(|note| note.id)
        .collect::<Vec<_>>();
    for entry in mutation.upserted {
        projected.retain(|id| id != &entry.note.id);
        projected.insert(
            (entry.position as usize).min(projected.len()),
            entry.note.id,
        );
    }
    assert_eq!(
        projected,
        store
            .scan()
            .unwrap()
            .notes
            .into_iter()
            .map(|note| note.id)
            .collect::<Vec<_>>()
    );
}

// ADR-0001: the raw save primitives (conditional write, create-if-absent,
// park) are deliberately private to the engine — re-exposing them over the
// FFI would let a shell re-stitch a per-platform save workflow and restart
// the drift `flush_draft` was built to end. This scans the exported-methods
// source directly so re-adding either verb to `NoteStore` fails loudly here
// instead of silently reappearing in the generated Kotlin/Swift bindings.
#[test]
fn raw_save_primitives_stay_off_the_note_store_ffi_surface() {
    let source = include_str!("../src/notes/store.rs");
    assert!(
        !source.contains("fn write_if_unchanged"),
        "write_if_unchanged must not be re-exposed on NoteStore (ADR-0001)"
    );
    assert!(
        !source.contains("fn create_if_absent"),
        "create_if_absent must not be re-exposed on NoteStore (ADR-0001)"
    );
    assert!(
        !source.contains("apply_guarded"),
        "apply_guarded must not be re-exposed on NoteStore"
    );
}

#[test]
fn bootstrap_makes_existing_note_content_searchable_through_bm25() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    let index_root = temp.path("index");

    fs::create_dir_all(&notes_root).unwrap();
    fs::write(
        notes_root.join("alpha.md"),
        "# Alpha\nuniquebootstrapkeyword",
    )
    .unwrap();

    let store = NoteStore::new(path_string(&notes_root));
    store
        .bootstrap(path_string(&index_root), default_sort_order())
        .unwrap();

    // 60s, not 10s: this waits for the background Tantivy indexer thread to
    // finish its first reconcile+commit, and on a contended CI runner (the
    // workspace suite runs alongside the pipeline's heavy jobs) that landed
    // just past 10s once — pipeline 32195 / job 201804.
    assert!(
        store.wait_until_search_ready(60_000),
        "keyword index never became ready"
    );

    let hits = store
        .search("uniquebootstrapkeyword".to_owned(), Some(10))
        .unwrap();
    assert!(
        hits.iter()
            .any(|hit| hit.note_id == "alpha" && hit.source == "bm25"),
        "expected alpha BM25 hit"
    );
}

#[test]
fn the_shell_hands_its_persisted_order_to_bootstrap_and_can_change_it_afterwards() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    let index_root = temp.path("index");

    fs::create_dir_all(&notes_root).unwrap();
    for leaf in ["beta.md", "alpha.md"] {
        fs::write(notes_root.join(leaf), "body").unwrap();
    }

    let store = NoteStore::new(path_string(&notes_root));
    let bootstrap = store
        .bootstrap(
            path_string(&index_root),
            NoteSortOrder {
                key: NoteSortKey::Name,
                direction: SortDirection::Ascending,
            },
        )
        .unwrap();
    let titles = |snapshot: &NoteSnapshot| {
        snapshot
            .notes
            .iter()
            .map(|note| note.title.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&bootstrap.snapshot), ["alpha", "beta"]);
    assert_eq!(titles(&store.scan().unwrap()), ["alpha", "beta"]);

    let flipped = store
        .set_sort_order(NoteSortOrder {
            key: NoteSortKey::Name,
            direction: SortDirection::Descending,
        })
        .unwrap();
    assert_eq!(titles(&flipped), ["beta", "alpha"]);
    assert_eq!(titles(&store.scan().unwrap()), ["beta", "alpha"]);
}

/// iOS and Android load a note's image through this export alone: it answers the shared
/// goldens (tests/conformance/vault-image-references.json), as desktop's commands do.
#[test]
fn vault_image_path_answers_the_shared_goldens() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/conformance/vault-image-references.json"
    ))
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let reference = case["reference"].as_str().unwrap();
        assert_eq!(
            vault_image_path(reference.to_owned()).as_deref(),
            case["file"].as_str(),
            "{reference}"
        );
    }
}

#[test]
fn scrub_crash_report_projects_the_store_workflow() {
    let temp = TempTree::new();
    let notes_root = temp.path("vault");
    fs::create_dir_all(notes_root.join("Work")).unwrap();
    fs::write(notes_root.join("Work/grocery list.md"), "").unwrap();
    let store = NoteStore::new(path_string(&notes_root));
    let report = serde_json::json!({
        "error": format!("cannot read {}/Work/grocery list.md", path_string(&notes_root)),
    })
    .to_string();

    assert_eq!(
        store.scrub_crash_report("crash-1.json".into(), report.clone()),
        futo_notes_store::LocalNoteStore::new(notes_root)
            .scrub_crash_report("crash-1.json", &report)
    );
    assert_eq!(
        store
            .scrub_crash_report("crash-1.json".into(), report)
            .as_deref(),
        Some(r#"{"error":"cannot read <vault>/<folder>/<note>.md"}"#)
    );
    assert_eq!(
        store.scrub_crash_report("crash-1.json".into(), "not json".into()),
        None
    );
}
