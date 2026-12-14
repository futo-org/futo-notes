//! Recovery of renames, and of notes the renames relinked: undo after a kill replays exactly
//! what the saved steps recorded and leaves any note changed since.
use super::*;

// Opus minor 3 / Codex M5: an edit to a note whose link a later rename in the same
// proposal rewrote is recognised as applied after a kill, and undo restores both exactly.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_and_a_rename_recovered_after_a_kill_undo_exactly() {
    within_20s(async {
        let original = "See [[B]] here.\nline two\n";
        let (dir, saved) = applied_then_killed(
            &[("A", original), ("B", "bee")],
            &["{\"id\":\"A\"}"],
            json!([
                {"op": "edit", "id": "A", "find": "line two", "replace": "line 2"},
                {"op": "rename", "id": "B", "title": "C"},
            ]),
        )
        .await;
        assert_eq!(
            note_on_disk(dir.path(), "A").unwrap(),
            "See [[C]] here.\nline 2\n"
        );

        let reopened = reopen(dir.path(), saved.last().unwrap());
        let applied = ProposalStatus::Applied {
            applied: 2,
            total: 2,
            failure: None,
        };
        assert_eq!(card(&reopened), applied);
        let report = undo(&reopened).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), original);
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "bee");
        assert!(note_on_disk(dir.path(), "C").is_none());
    })
    .await;
}

// Codex round 3 major: a renamed note a later rename in the same proposal relinked is
// recognised as landed after a kill (from the recorded steps), and undo puts both notes and
// the link back. An older file without recorded steps gets no undo.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renames_that_relink_each_other_recover_and_undo_exactly() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "to [[B]]"), ("B", "bee")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
            ]),
        )
        .await;
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "to [[B2]]");

        // A file saved before the steps were recorded tells nothing: no undo at all.
        let legacy = reopen(dir.path(), &without_progress(saved.last().unwrap()));
        assert!(failure_text(&legacy).contains("Could not tell"));
        let undone = undo_result(&legacy).await;
        assert!(
            undone.is_err() || undone.as_ref().unwrap().undone.is_empty(),
            "{undone:?}"
        );
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "to [[B2]]");

        let reopened = reopen(dir.path(), saved.last().unwrap());
        let applied = ProposalStatus::Applied {
            applied: 2,
            total: 2,
            failure: None,
        };
        assert_eq!(card(&reopened), applied);
        let report = undo(&reopened).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "to [[B]]");
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "bee");
        assert!(note_on_disk(dir.path(), "A2").is_none());
        assert!(note_on_disk(dir.path(), "B2").is_none());
    })
    .await;
}

// Codex round 4 blocker: three renames landed and were checkpointed; afterwards a note
// they relinked is put back to an intermediate text by hand. Undo must leave it alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_outside_edit_to_an_intermediate_text_is_left_alone_by_undo() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "[[B]] [[C]]"), ("B", "bee"), ("C", "sea")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
                {"op": "rename", "id": "C", "title": "C2"},
            ]),
        )
        .await;
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "[[B2]] [[C2]]");
        write_note(dir.path(), "A2", "[[B2]] [[C]]");

        let reopened = reopen(dir.path(), saved.last().unwrap());
        let report = undo(&reopened).await;
        assert!(
            report.skipped.iter().any(|note| note.id == "A2"),
            "{:?}",
            report.skipped
        );
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "[[B2]] [[C]]");
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "bee");
        assert_eq!(note_on_disk(dir.path(), "C").unwrap(), "sea");
    })
    .await;
}

// Codex round 4 blocker: a note an outside writer pointed at the new name before the apply
// is not the rename's doing; undo after a kill must not rewrite it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_written_outside_before_the_apply_is_not_claimed_by_a_rename() {
    within_20s(async {
        let (dir, saved) = applied_then_killed_with(
            &[("A", "aye"), ("B", "see [[A]]")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
            ]),
            |root| write_note(root, "B", "see [[A2]]"),
        )
        .await;
        // Killed after the first rename, before the second.
        let reopened = reopen(dir.path(), &saved[1]);
        let report = undo(&reopened).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "aye");
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A2]]");
    })
    .await;
}
