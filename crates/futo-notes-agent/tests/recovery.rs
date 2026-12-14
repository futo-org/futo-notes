//! Seam tests for an app killed while an approved proposal was applying: the conversation
//! file the shell last wrote is reopened in a fresh session on the same vault.
#[allow(dead_code)]
mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{
    AgentError, AgentEvent, AgentSession, Conversation, Phase, ProposalStatus, TranscriptItem,
};
use futo_notes_store::LocalNoteStore;
use serde_json::json;
use tempfile::TempDir;

async fn within_20s<F: std::future::Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

/// Edits Draft, deletes Old and creates Ideas/New, approved and run to the end. Returns every
/// snapshot the session asked the shell to save while applying, in order: the one before the
/// first change, then one after each operation landed. A kill leaves the newest one written.
async fn approved_then_killed() -> (TempDir, Vec<String>) {
    let (dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
    let operations = json!([
        {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
        {"op": "delete", "id": "Old"},
        {"op": "create", "title": "New", "folder": "Ideas", "content": "fresh"},
    ]);
    let arguments = json!({"summary": "tidy", "operations": operations}).to_string();
    let stand = stand(vec![
        tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
        tool_call("call_2", "propose_changes", &[&arguments]),
        text_reply(&["Done."]),
    ])
    .await;
    let recorder = Arc::new(Recorder::default());
    let session = session(store, &stand, recorder.clone());
    session.send("tidy up".into()).unwrap();
    recorder
        .wait_for(|e| matches!(e, AgentEvent::ProposalAwaitingApproval { .. }))
        .await;
    session.approve().unwrap();
    recorder
        .wait_for(|e| matches!(e, AgentEvent::Finished { .. }))
        .await;
    assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
    assert!(note_on_disk(dir.path(), "Old").is_none());
    assert_eq!(note_on_disk(dir.path(), "Ideas/New").unwrap(), "fresh");
    let saved = recorder.saved();
    assert_eq!(
        saved.len(),
        4,
        "one save before the apply and one per operation"
    );
    (dir, saved)
}

/// The snapshot as a build that did not record progress wrote it.
fn without_progress(json: &str) -> String {
    let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
    for record in value["proposals"].as_array_mut().unwrap() {
        record.as_object_mut().unwrap().remove("landed");
    }
    value.to_string()
}

fn reopen(root: &Path, json: &str) -> AgentSession {
    let store = Arc::new(LocalNoteStore::new(root.to_path_buf()));
    AgentSession::open(
        store,
        Conversation::from_json(json).unwrap(),
        Arc::new(Recorder::default()),
        tokio::runtime::Handle::current(),
    )
}

fn card(session: &AgentSession) -> ProposalStatus {
    session
        .transcript()
        .into_iter()
        .find_map(|item| match item {
            TranscriptItem::Proposal { status, .. } => Some(status),
            _ => None,
        })
        .expect("a proposal card")
}

async fn undo(session: &AgentSession) -> futo_notes_agent::UndoReport {
    let session = session.clone();
    tokio::task::spawn_blocking(move || session.undo("p1"))
        .await
        .unwrap()
        .expect("the reopened proposal can be undone")
}

fn write_note(root: &Path, id: &str, text: &str) {
    std::fs::write(note_path(root, id), text).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_after_the_apply_reopens_applied_and_undo_restores_every_note() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;

        let reopened = reopen(dir.path(), &saved[3]);
        let applied = ProposalStatus::Applied {
            applied: 3,
            total: 3,
            failure: None,
        };
        assert_eq!(card(&reopened), applied);
        assert_eq!(reopened.phase(), Phase::Idle);
        assert_eq!(reopened.approve(), Err(AgentError::NotAwaitingApproval));
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");

        let report = undo(&reopened).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(report.undone.len(), 3);
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_mid_batch_reopens_partially_applied_and_never_applies_the_rest() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        // Only the first operation (the edit) had landed.
        write_note(dir.path(), "Old", "bye");
        std::fs::remove_file(note_path(dir.path(), "Ideas/New")).unwrap();

        let reopened = reopen(dir.path(), &saved[1]);
        let ProposalStatus::Applied {
            applied: 1,
            total: 3,
            failure: Some(failure),
        } = card(&reopened)
        else {
            panic!("expected Applied 1 of 3, got {:?}", card(&reopened));
        };
        assert!(
            failure.contains("Old") && failure.contains("Ideas/New"),
            "{failure}"
        );
        assert_eq!(reopened.approve(), Err(AgentError::NotAwaitingApproval));
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());

        let report = undo(&reopened).await;
        assert_eq!(report.undone, ["Draft"]);
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_before_the_first_change_reopens_awaiting_approval() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        write_note(dir.path(), "Draft", "one two");
        write_note(dir.path(), "Old", "bye");
        std::fs::remove_file(note_path(dir.path(), "Ideas/New")).unwrap();

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(card(&reopened), ProposalStatus::Pending);
        assert_eq!(reopened.phase(), Phase::AwaitingApproval);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_changed_after_the_kill_is_reported_and_left_alone_by_undo() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        write_note(dir.path(), "Draft", "changed on another device");

        let reopened = reopen(dir.path(), &saved[3]);
        let ProposalStatus::Applied {
            applied: 2,
            total: 3,
            failure: Some(failure),
        } = card(&reopened)
        else {
            panic!("expected Applied 2 of 3, got {:?}", card(&reopened));
        };
        assert!(failure.contains("Draft"), "{failure}");

        let report = undo(&reopened).await;
        assert_eq!(report.undone.len(), 2);
        assert_eq!(
            note_on_disk(dir.path(), "Draft").unwrap(),
            "changed on another device"
        );
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
    })
    .await;
}

/// Approves `operations` after the given reads and runs the apply to the end. Returns the
/// snapshots saved while applying (see `approved_then_killed`).
async fn applied_then_killed(
    files: &[(&str, &str)],
    reads: &[&str],
    operations: serde_json::Value,
) -> (TempDir, Vec<String>) {
    let (dir, store) = vault(files);
    let arguments = json!({"summary": "change", "operations": operations}).to_string();
    let mut scripts: Vec<Script> = reads
        .iter()
        .enumerate()
        .map(|(at, read)| tool_call(&format!("read_{at}"), "read_note", &[read]))
        .collect();
    scripts.push(tool_call("propose", "propose_changes", &[&arguments]));
    scripts.push(text_reply(&["Done."]));
    let stand = stand(scripts).await;
    let recorder = Arc::new(Recorder::default());
    let session = session(store, &stand, recorder.clone());
    session.send("go".into()).unwrap();
    recorder
        .wait_for(|e| matches!(e, AgentEvent::ProposalAwaitingApproval { .. }))
        .await;
    session.approve().unwrap();
    recorder
        .wait_for(|e| matches!(e, AgentEvent::Finished { .. }))
        .await;
    let saved = recorder.saved();
    assert!(!saved.is_empty(), "a save before the apply");
    (dir, saved)
}

fn failure_text(session: &AgentSession) -> String {
    match card(session) {
        ProposalStatus::Applied { failure, .. } => failure.unwrap_or_default(),
        other => panic!("expected Applied, got {other:?}"),
    }
}

// Codex B3: a rename cut off, then another device puts different text at the new name.
// Recovery must not claim that note, so undo cannot move somebody else's note.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_renamed_note_changed_after_the_kill_is_not_claimed() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Draft", "my draft")],
            &[],
            json!([{"op": "rename", "id": "Draft", "title": "Published"}]),
        )
        .await;
        write_note(dir.path(), "Published", "someone else's note");

        let reopened = reopen(dir.path(), saved.last().unwrap());
        assert!(failure_text(&reopened).contains("Draft"));
        let session = reopened.clone();
        let undone = tokio::task::spawn_blocking(move || session.undo("p1"))
            .await
            .unwrap();
        assert!(
            undone.is_err() || undone.as_ref().unwrap().undone.is_empty(),
            "{undone:?}"
        );
        assert_eq!(
            note_on_disk(dir.path(), "Published").unwrap(),
            "someone else's note"
        );
        assert!(note_on_disk(dir.path(), "Draft").is_none());
    })
    .await;
}

// Codex B3: the apply never reached a create, and a note with the same text was made
// meanwhile. The create is not the apply's: the snapshot says nothing had landed, and an
// older snapshot without that count sees the earlier operation plainly did not land.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_matching_note_after_an_unlanded_operation_is_not_claimed() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Old", "bye")],
            &[],
            json!([
                {"op": "delete", "id": "Old"},
                {"op": "create", "title": "Todo", "content": "milk"},
            ]),
        )
        .await;
        // Killed before the first change; Todo with the same text was made elsewhere.
        write_note(dir.path(), "Old", "bye");

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(card(&reopened), ProposalStatus::Pending);

        let reopened = reopen(dir.path(), &without_progress(&saved[0]));
        let failure = failure_text(&reopened);
        assert!(failure.contains("Could not tell"), "{failure}");
        let session = reopened.clone();
        let _ = tokio::task::spawn_blocking(move || session.undo("p1"))
            .await
            .unwrap();
        assert_eq!(note_on_disk(dir.path(), "Todo").unwrap(), "milk");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
    })
    .await;
}

async fn undo_result(session: &AgentSession) -> Result<futo_notes_agent::UndoReport, AgentError> {
    let session = session.clone();
    tokio::task::spawn_blocking(move || session.undo("p1"))
        .await
        .unwrap()
}

// Opus m4: killed before a first-in-order delete ran, then the note was deleted elsewhere.
// A missing note proves nothing, so undo must not bring it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_note_for_a_delete_that_may_not_have_run_is_not_claimed() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Old", "bye"), ("Draft", "one two")],
            &["{\"id\":\"Draft\"}"],
            json!([
                {"op": "delete", "id": "Old"},
                {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
            ]),
        )
        .await;
        // The edit never ran; Old is gone, by the apply or by another device.
        write_note(dir.path(), "Draft", "one two");

        for snapshot in [saved[0].clone(), without_progress(&saved[0])] {
            let reopened = reopen(dir.path(), &snapshot);
            let failure = failure_text(&reopened);
            assert!(failure.contains("Could not tell"), "{failure}");
            let undone = undo_result(&reopened).await;
            assert!(
                undone.is_err() || undone.as_ref().unwrap().undone.is_empty(),
                "{undone:?}"
            );
            assert!(note_on_disk(dir.path(), "Old").is_none());
        }
    })
    .await;
}

// Opus m4: killed before a first-in-order create ran, and a note with its exact text
// arrived at its name from elsewhere. Undo must not delete somebody else's note.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_whose_text_arrived_from_elsewhere_is_not_claimed() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Draft", "one two")],
            &["{\"id\":\"Draft\"}"],
            json!([
                {"op": "create", "title": "Todo", "content": "milk"},
                {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
            ]),
        )
        .await;
        write_note(dir.path(), "Draft", "one two");

        for snapshot in [saved[0].clone(), without_progress(&saved[0])] {
            let reopened = reopen(dir.path(), &snapshot);
            let failure = failure_text(&reopened);
            assert!(failure.contains("Could not tell"), "{failure}");
            let _ = undo_result(&reopened).await;
            assert_eq!(note_on_disk(dir.path(), "Todo").unwrap(), "milk");
        }
    })
    .await;
}

// Opus m4: the progress saved after each operation proves a delete landed even when
// nothing after it did, so it keeps its undo.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_delete_the_saved_progress_proves_keeps_its_undo() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Old", "bye")],
            &[],
            json!([
                {"op": "delete", "id": "Old"},
                {"op": "create", "title": "Todo", "content": "milk"},
            ]),
        )
        .await;
        // Killed after the delete, before the create.
        std::fs::remove_file(note_path(dir.path(), "Todo")).unwrap();

        let reopened = reopen(dir.path(), &saved[1]);
        let ProposalStatus::Applied {
            applied: 1,
            total: 2,
            ..
        } = card(&reopened)
        else {
            panic!("expected Applied 1 of 2, got {:?}", card(&reopened));
        };
        let report = undo(&reopened).await;
        assert_eq!(report.undone, ["Old"]);
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
    })
    .await;
}

// Codex B3: a note that cannot be read proves nothing; it is not a landed delete.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_note_is_not_taken_for_a_landed_delete() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Old", "bye")],
            &[],
            json!([{"op": "delete", "id": "Old"}]),
        )
        .await;
        std::fs::write(note_path(dir.path(), "Old"), [0xff, 0xfe, 0x00]).unwrap();

        let reopened = reopen(dir.path(), saved.last().unwrap());
        let ProposalStatus::Applied {
            applied: 0,
            failure: Some(failure),
            ..
        } = card(&reopened)
        else {
            panic!("expected nothing applied, got {:?}", card(&reopened));
        };
        assert!(failure.contains("Could not tell"), "{failure}");
    })
    .await;
}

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
// recognised as landed after a kill, and undo puts both notes and the link back.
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

        for snapshot in [
            saved.last().unwrap().clone(),
            without_progress(saved.last().unwrap()),
        ] {
            let reopened = reopen(dir.path(), &snapshot);
            let applied = ProposalStatus::Applied {
                applied: 2,
                total: 2,
                failure: None,
            };
            assert_eq!(card(&reopened), applied);
        }
        let reopened = reopen(dir.path(), saved.last().unwrap());
        let report = undo(&reopened).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "to [[B]]");
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "bee");
        assert!(note_on_disk(dir.path(), "A2").is_none());
        assert!(note_on_disk(dir.path(), "B2").is_none());
    })
    .await;
}
