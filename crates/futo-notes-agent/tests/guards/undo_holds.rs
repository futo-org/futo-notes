//! Undo leaves a note alone once it is no longer only the agent's: a note skipped, or held
//! back by a later step whose undo was refused, matched the way storage matches names.
use super::*;

// Codex round 3 major: undo skips a note whose links it could not restore, and every
// earlier step on that note too, even if its text happens to match an earlier state.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_undo_skipped_is_not_touched_by_an_earlier_step() {
    within_20s(async {
        let (dir, session, recorder) = approved(
            &[("A", "aye")],
            &[],
            json!([
                {"op": "create", "title": "B", "content": "see [[A]]"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        assert_eq!(applied_counts(&recorder), (2, 2, None));
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A2]]");
        // The user puts the link back by hand.
        std::fs::write(note_path(dir.path(), "B"), "see [[A]]").unwrap();

        let report = undo_p1(&session).await;
        assert!(
            report.skipped.iter().any(|note| note.id == "B"),
            "{:?}",
            report.skipped
        );
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A]]");
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "aye");
    })
    .await;
}

// Codex round 5 blocker 2, live: the rename's undo is refused (A2 edited by hand), so every
// earlier step touching a note it touched is skipped too: B, which it relinked and the user
// put back by hand, is not deleted by the create's undo.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_rename_undo_holds_back_the_create_of_a_note_it_relinked() {
    within_20s(async {
        let (dir, session, recorder) = approved(
            &[("A", "aye")],
            &[],
            json!([
                {"op": "create", "title": "B", "content": "see [[A]]"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        assert_eq!(applied_counts(&recorder), (2, 2, None));
        std::fs::write(note_path(dir.path(), "B"), "see [[A]]").unwrap();
        std::fs::write(note_path(dir.path(), "A2"), "aye, edited").unwrap();

        let report = undo_p1(&session).await;
        let skipped: Vec<&str> = report.skipped.iter().map(|n| n.id.as_str()).collect();
        assert!(
            skipped.contains(&"A2") && skipped.contains(&"B"),
            "{skipped:?}"
        );
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A]]");
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "aye, edited");
        assert!(report.undone.is_empty(), "{:?}", report.undone);
    })
    .await;
}

// Codex round 5 blocker 3: undo targets a note by its exact id. A note with the same name in
// another case (one file on a case-insensitive disk) is somebody else's and is not deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_leaves_a_note_whose_name_differs_only_in_case() {
    within_20s(async {
        let (dir, session, _) = approved(
            &[],
            &[],
            json!([{"op": "create", "title": "Draft", "content": ""}]),
        )
        .await;
        std::fs::remove_file(note_path(dir.path(), "Draft")).unwrap();
        std::fs::write(note_path(dir.path(), "draft"), "").unwrap();

        let report = undo_p1(&session).await;
        assert!(report.undone.is_empty(), "{:?}", report.undone);
        assert_eq!(note_on_disk(dir.path(), "draft").unwrap(), "");
    })
    .await;
}

// Codex round 6: the create records `work/B` while the rename's relink records `Work/B`
// (one folder on a case-insensitive disk). A refused rename undo holds that note back
// under either spelling, so the create's undo does not delete B.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_note_is_held_under_any_folder_casing() {
    within_20s(async {
        let (dir, session, recorder) = approved(
            &[("A", "aye"), ("Work/Seed", "seed")],
            &[],
            json!([
                {"op": "create", "title": "B", "folder": "work", "content": "see [[A]]"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        let created = applied_counts(&recorder);
        // Name the folder as the create spelled it, put B's link back by hand, edit A2.
        let (upper, lower) = (dir.path().join("Work"), dir.path().join("work"));
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        if names.iter().any(|n| n == "Work") && !names.iter().any(|n| n == "work") {
            std::fs::rename(&upper, dir.path().join("tmp-work")).unwrap();
            std::fs::rename(dir.path().join("tmp-work"), &lower).unwrap();
        }
        let b = lower.join("B.md");
        if !b.exists() {
            // A case-sensitive disk keeps two folders; the repro needs one.
            assert_ne!(
                created,
                (2, 2, None),
                "work/B should have been refused or merged"
            );
            return;
        }
        std::fs::write(&b, "see [[A]]").unwrap();
        std::fs::write(note_path(dir.path(), "A2"), "aye, edited").unwrap();

        let report = undo_p1(&session).await;
        assert!(b.exists(), "B was deleted: {report:?}");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "see [[A]]");
    })
    .await;
}
