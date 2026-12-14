//! `apply_guarded` paths that need the in-crate install hook or failure injection.
use super::*;

fn create(id: &str, content: &str) -> GuardedChange {
    GuardedChange::Create {
        id: id.into(),
        content: content.into(),
    }
}

// A writer outside the store landing at the approved id between the check and the
// install: the guarded create refuses rather than installing under a suffixed name.
#[test]
fn a_guarded_create_refuses_a_name_taken_in_the_install_window() {
    let root = TestRoot::new();
    let store = store(&root);
    store.set_install_window_hook(plant_once(&root, "peer wrote here"));

    let results = store
        .apply_guarded(&[create("Plan", "mine")], OnRefusal::Stop)
        .unwrap();

    assert!(
        matches!(&results[0], GuardedResult::Refused { reason } if reason.contains("Plan")),
        "{results:?}"
    );
    assert_eq!(store.read("Plan").unwrap(), "peer wrote here");
    assert!(!root.0.join("Plan-2.md").exists());
    assert_eq!(vault::note_paths(&root.0).len(), 1);
}

// An engine error after the bytes landed still changed the vault: the change is
// applied (with the error as a warning), so the caller records its undo.
#[test]
fn a_create_delete_or_rename_that_errs_after_landing_is_applied() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "Old", "bye").unwrap();
    store.create("", "Draft", "keep").unwrap();
    let changes = [
        create("New", "fresh"),
        GuardedChange::Delete {
            id: "Old".into(),
            expected: "bye".into(),
        },
        GuardedChange::Rename {
            from: "Draft".into(),
            to: "Final".into(),
            expected: Some("keep".into()),
            relink: true,
        },
    ];
    for (index, change) in changes.iter().enumerate() {
        crate::guarded::fail_after_landing();
        let results = store
            .apply_guarded(std::slice::from_ref(change), OnRefusal::Stop)
            .unwrap();
        let GuardedResult::Applied { mutation, .. } = &results[0] else {
            panic!("change {index}: {results:?}");
        };
        assert!(
            mutation.warnings.iter().any(|w| w.contains("injected")),
            "change {index}: {mutation:?}"
        );
    }
    assert_eq!(store.read("New").unwrap(), "fresh");
    assert!(!root.0.join("Old.md").exists());
    assert_eq!(store.read("Final").unwrap(), "keep");
}

// A rename without relinking leaves every other note's bytes alone; with relinking,
// the result carries each rewritten note's text before and after.
#[test]
fn a_guarded_rename_reports_its_backlink_rewrites_and_can_skip_them() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "A", "see [[B]]").unwrap();
    store.create("", "B", "bee").unwrap();

    let rename = |from: &str, to: &str, relink| GuardedChange::Rename {
        from: from.into(),
        to: to.into(),
        expected: Some("bee".into()),
        relink,
    };
    let results = store
        .apply_guarded(&[rename("B", "C", true)], OnRefusal::Stop)
        .unwrap();
    let GuardedResult::Applied { relinked, .. } = &results[0] else {
        panic!("{results:?}");
    };
    assert_eq!(
        relinked,
        &[RelinkedNote {
            id: "A".into(),
            before: "see [[B]]".into(),
            after: "see [[C]]".into(),
        }]
    );

    let results = store
        .apply_guarded(&[rename("C", "B", false)], OnRefusal::Stop)
        .unwrap();
    let GuardedResult::Applied { relinked, .. } = &results[0] else {
        panic!("{results:?}");
    };
    assert!(relinked.is_empty());
    assert_eq!(store.read("A").unwrap(), "see [[C]]");
    assert_eq!(store.read("B").unwrap(), "bee");
}

// Opus m2: a rename whose self-link was rewritten, then the engine erred, still moved the
// note: it is applied, so its undo is kept.
#[test]
fn a_rename_of_a_self_linking_note_that_errs_after_landing_is_applied() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "Draft", "see [[Draft]]").unwrap();

    crate::guarded::fail_after_landing();
    let results = store
        .apply_guarded(
            &[GuardedChange::Rename {
                from: "Draft".into(),
                to: "Final".into(),
                expected: Some("see [[Draft]]".into()),
                relink: true,
            }],
            OnRefusal::Stop,
        )
        .unwrap();
    let GuardedResult::Applied {
        mutation, prior, ..
    } = &results[0]
    else {
        panic!("{results:?}");
    };
    assert!(mutation.warnings.iter().any(|w| w.contains("injected")));
    assert_eq!(prior.as_deref(), Some("see [[Draft]]"));
    assert!(!root.0.join("Draft.md").exists());
    assert_eq!(store.read("Final").unwrap(), "see [[Final]]");
}

// Opus N1: a rename's backlink rewrite in a note a later rename in the batch moves does not
// fail that rename's guard; an edit outside the batch still does.
#[test]
fn a_batch_carries_its_own_backlink_rewrites_into_later_guards() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "A", "aye").unwrap();
    store.create("", "B", "see [[A]]").unwrap();
    let rename = |from: &str, to: &str, expected: &str| GuardedChange::Rename {
        from: from.into(),
        to: to.into(),
        expected: Some(expected.into()),
        relink: true,
    };

    let results = store
        .apply_guarded(
            &[rename("A", "A2", "aye"), rename("B", "B2", "see [[A]]")],
            OnRefusal::Stop,
        )
        .unwrap();
    assert!(
        results
            .iter()
            .all(|r| matches!(r, GuardedResult::Applied { .. })),
        "{results:?}"
    );
    assert_eq!(store.read("B2").unwrap(), "see [[A2]]");

    let results = store
        .apply_guarded(&[rename("B2", "B3", "see [[A]]")], OnRefusal::Stop)
        .unwrap();
    assert!(
        matches!(&results[0], GuardedResult::Refused { .. }),
        "{results:?}"
    );
}

// Codex round 3 major: a note the batch relinked whose text before the batch was not what
// the caller recorded is refused, even when the relink happens to produce the recorded text.
#[test]
fn a_relinked_note_whose_recorded_text_never_matched_is_refused() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "A", "aye").unwrap();
    // Proposed while B said [[A2]]; changed to [[A]] before the apply.
    store.create("", "B", "see [[A]]").unwrap();
    let rename = |from: &str, to: &str, expected: &str| GuardedChange::Rename {
        from: from.into(),
        to: to.into(),
        expected: Some(expected.into()),
        relink: true,
    };

    let results = store
        .apply_guarded(
            &[rename("A", "A2", "aye"), rename("B", "B2", "see [[A2]]")],
            OnRefusal::Stop,
        )
        .unwrap();
    assert!(
        matches!(&results[0], GuardedResult::Applied { .. }),
        "{results:?}"
    );
    assert!(
        matches!(&results[1], GuardedResult::Refused { reason } if reason.contains("changed")),
        "{results:?}"
    );
    assert!(root.0.join("B.md").exists());
}

// Codex round 3 blocker 3: an outside writer changes the moved note right after the move.
// The rename reports the text it wrote, not the outside bytes, so undo refuses to restore
// over the outside edit.
#[test]
fn a_rename_reports_the_text_it_moved_not_an_outside_edit_after_it() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "Draft", "see [[Draft]]").unwrap();
    let path = root.0.join("Final.md");
    crate::guarded::after_landing(Box::new(move || {
        std::fs::write(&path, "outside edit").unwrap();
    }));

    let results = store
        .apply_guarded(
            &[GuardedChange::Rename {
                from: "Draft".into(),
                to: "Final".into(),
                expected: Some("see [[Draft]]".into()),
                relink: true,
            }],
            OnRefusal::Stop,
        )
        .unwrap();
    let GuardedResult::Applied { after, .. } = &results[0] else {
        panic!("{results:?}");
    };
    assert_eq!(after.as_deref(), Some("see [[Final]]"));

    let undo = store
        .apply_guarded(
            &[GuardedChange::Rename {
                from: "Final".into(),
                to: "Draft".into(),
                expected: after.clone(),
                relink: false,
            }],
            OnRefusal::Stop,
        )
        .unwrap();
    assert!(
        matches!(&undo[0], GuardedResult::Refused { .. }),
        "{undo:?}"
    );
    assert_eq!(store.read("Final").unwrap(), "outside edit");
}

// Codex round 3 blocker 2: a checkpoint that fails after the last change is reported.
#[test]
fn a_checkpoint_failure_after_the_last_change_is_reported() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "Old", "bye").unwrap();

    let batch = store
        .apply_guarded_with(
            &[GuardedChange::Delete {
                id: "Old".into(),
                expected: "bye".into(),
            }],
            OnRefusal::Stop,
            &mut |_: &GuardedResult| Err("disk full".to_owned()),
        )
        .unwrap();
    assert!(matches!(&batch.results[0], GuardedResult::Applied { .. }));
    assert_eq!(batch.checkpoint_failure.as_deref(), Some("disk full"));
}

// Codex round 4 major: the move lands but rewriting its link to itself fails. The rename
// records the text that is really there, so undoing the move still works.
#[test]
fn a_rename_whose_self_link_rewrite_failed_keeps_the_undo_of_the_move() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("", "Draft", "see [[Draft]]").unwrap();

    crate::relink::fail_relink_write(Some("Final"));
    let results = store
        .apply_guarded(
            &[GuardedChange::Rename {
                from: "Draft".into(),
                to: "Final".into(),
                expected: Some("see [[Draft]]".into()),
                relink: true,
            }],
            OnRefusal::Stop,
        )
        .unwrap();
    crate::relink::fail_relink_write(None);
    let GuardedResult::Applied { after, .. } = &results[0] else {
        panic!("{results:?}");
    };
    assert_eq!(store.read("Final").unwrap(), "see [[Draft]]");
    assert_eq!(after.as_deref(), Some("see [[Draft]]"));

    let undo = store
        .apply_guarded(
            &[GuardedChange::Rename {
                from: "Final".into(),
                to: "Draft".into(),
                expected: after.clone(),
                relink: false,
            }],
            OnRefusal::Stop,
        )
        .unwrap();
    assert!(
        matches!(&undo[0], GuardedResult::Applied { .. }),
        "{undo:?}"
    );
    assert_eq!(store.read("Draft").unwrap(), "see [[Draft]]");
}

// Codex round 5: a guarded change names a note by its exact id. On a case-insensitive disk
// `Draft` opens `draft`, a different note; replacing, deleting or moving it is refused.
#[test]
fn a_guarded_change_refuses_a_note_stored_under_another_case() {
    let root = TestRoot::new();
    let store = store(&root);
    std::fs::write(root.0.join("draft.md"), "").unwrap();
    let changes = [
        GuardedChange::Delete {
            id: "Draft".into(),
            expected: String::new(),
        },
        GuardedChange::Replace {
            id: "Draft".into(),
            expected: String::new(),
            content: "mine".into(),
        },
        GuardedChange::Rename {
            from: "Draft".into(),
            to: "Final".into(),
            expected: Some(String::new()),
            relink: false,
        },
    ];

    let results = store.apply_guarded(&changes, OnRefusal::Skip).unwrap();

    for result in &results {
        assert!(
            matches!(result, GuardedResult::Refused { reason } if reason.contains("no longer exists")),
            "{results:?}"
        );
    }
    let names: Vec<_> = std::fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    assert_eq!(names, ["draft.md"]);
    assert_eq!(
        std::fs::read_to_string(root.0.join("draft.md")).unwrap(),
        ""
    );
}
