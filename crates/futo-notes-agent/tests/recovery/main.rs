//! Seam tests for an app killed while an approved proposal was applying: the conversation
//! file the shell last wrote is reopened in a fresh session on the same vault.
#[allow(dead_code)]
#[path = "../common/mod.rs"]
mod common;
mod renames;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{
    AgentError, AgentEvent, AgentSession, Conversation, Phase, ProposalStatus, RecoveredOutcome,
    TranscriptItem,
};
use futo_notes_store::LocalNoteStore;
use serde_json::json;
use tempfile::TempDir;
use RecoveredOutcome::{Applied, NotApplied, Uncertain};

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

/// Each operation's recovered outcome, in proposal order, as `(op, id, outcome)`.
fn outcomes(session: &AgentSession) -> Vec<(String, String, RecoveredOutcome)> {
    match card(session) {
        ProposalStatus::Recovered { operations } => operations
            .into_iter()
            .map(|operation| (operation.op, operation.id, operation.outcome))
            .collect(),
        other => panic!("expected Recovered, got {other:?}"),
    }
}

fn outcome(op: &str, id: &str, outcome: RecoveredOutcome) -> (String, String, RecoveredOutcome) {
    (op.to_owned(), id.to_owned(), outcome)
}

/// A recovered proposal offers no Undo: undo is refused and changes nothing.
async fn assert_no_undo(session: &AgentSession) {
    let undoing = session.clone();
    let result = tokio::task::spawn_blocking(move || undoing.undo("p1"))
        .await
        .unwrap();
    assert_eq!(result.err(), Some(AgentError::NotUndoable));
}

fn write_note(root: &Path, id: &str, text: &str) {
    std::fs::write(note_path(root, id), text).unwrap();
}

/// Approves `operations` after the given reads and runs the apply to the end. Returns the
/// snapshots saved while applying (see `approved_then_killed`).
async fn applied_then_killed(
    files: &[(&str, &str)],
    reads: &[&str],
    operations: serde_json::Value,
) -> (TempDir, Vec<String>) {
    applied_then_killed_with(files, reads, operations, |_| {}).await
}

/// `applied_then_killed`, with `meanwhile` run on the vault while the proposal awaits approval.
async fn applied_then_killed_with(
    files: &[(&str, &str)],
    reads: &[&str],
    operations: serde_json::Value,
    meanwhile: impl FnOnce(&Path),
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
    meanwhile(dir.path());
    session.approve().unwrap();
    recorder
        .wait_for(|e| matches!(e, AgentEvent::Finished { .. }))
        .await;
    let saved = recorder.saved();
    assert!(!saved.is_empty(), "a save before the apply");
    (dir, saved)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_after_the_apply_reports_every_operation_applied_with_no_undo() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;

        let reopened = reopen(dir.path(), &saved[3]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("edit", "Draft", Applied),
                outcome("delete", "Old", Applied),
                outcome("create", "Ideas/New", Applied),
            ]
        );
        assert_eq!(reopened.phase(), Phase::Idle);
        assert_eq!(reopened.approve(), Err(AgentError::NotAwaitingApproval));
        assert!(reopened.transcript().iter().any(|item| matches!(
            item,
            TranscriptItem::Notice { text } if text.contains("Undo is not offered after a crash")
        )));
        assert_no_undo(&reopened).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
        assert!(note_on_disk(dir.path(), "Old").is_none());
        assert_eq!(note_on_disk(dir.path(), "Ideas/New").unwrap(), "fresh");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_mid_batch_reports_each_operation_and_never_applies_the_rest() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        // Only the first operation (the edit) had landed.
        write_note(dir.path(), "Old", "bye");
        std::fs::remove_file(note_path(dir.path(), "Ideas/New")).unwrap();

        let reopened = reopen(dir.path(), &saved[1]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("edit", "Draft", Applied),
                outcome("delete", "Old", NotApplied),
                outcome("create", "Ideas/New", NotApplied),
            ]
        );
        assert_eq!(reopened.approve(), Err(AgentError::NotAwaitingApproval));
        assert_no_undo(&reopened).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
    })
    .await;
}

// Codex round 6: once applying began, the proposal never waits for approval again, even
// when nothing landed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_before_the_first_change_reports_nothing_applied() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        write_note(dir.path(), "Draft", "one two");
        write_note(dir.path(), "Old", "bye");
        std::fs::remove_file(note_path(dir.path(), "Ideas/New")).unwrap();

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("edit", "Draft", NotApplied),
                outcome("delete", "Old", NotApplied),
                outcome("create", "Ideas/New", NotApplied),
            ]
        );
        assert_eq!(reopened.phase(), Phase::Idle);
        assert_eq!(reopened.approve(), Err(AgentError::NotAwaitingApproval));
    })
    .await;
}

// The operation under way when the app died may have landed: a missing note for a delete
// proves nothing (another device may have deleted it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_operation_under_way_is_could_not_tell_unless_it_plainly_never_ran() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;
        // The edit landed; the delete was under way; the create never ran.
        std::fs::remove_file(note_path(dir.path(), "Ideas/New")).unwrap();

        let reopened = reopen(dir.path(), &saved[1]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("edit", "Draft", Applied),
                outcome("delete", "Old", Uncertain),
                outcome("create", "Ideas/New", NotApplied),
            ]
        );
        assert_no_undo(&reopened).await;
        assert!(note_on_disk(dir.path(), "Old").is_none());
    })
    .await;
}

// A file saved without the landed count tells nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_without_the_count_reports_every_operation_as_could_not_tell() {
    within_20s(async {
        let (dir, saved) = approved_then_killed().await;

        let reopened = reopen(dir.path(), &without_progress(&saved[3]));
        assert!(outcomes(&reopened).iter().all(|(_, _, o)| *o == Uncertain));
        assert_no_undo(&reopened).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
    })
    .await;
}

// Codex B3: the apply never reached a create, and a note with the same text was made
// meanwhile: the create is not claimed; an older file without the count claims nothing.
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
        write_note(dir.path(), "Old", "bye");

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("delete", "Old", NotApplied),
                outcome("create", "Todo", NotApplied),
            ]
        );
        assert_no_undo(&reopened).await;

        let reopened = reopen(dir.path(), &without_progress(&saved[0]));
        assert!(outcomes(&reopened).iter().all(|(_, _, o)| *o == Uncertain));
        assert_no_undo(&reopened).await;
        assert_eq!(note_on_disk(dir.path(), "Todo").unwrap(), "milk");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
    })
    .await;
}

// Opus m4: killed before a first-in-order create ran, and a note with its exact text
// arrived at its name from elsewhere: the create cannot be told apart, so it is not claimed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_whose_text_arrived_from_elsewhere_is_could_not_tell() {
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

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(
            outcomes(&reopened),
            [
                outcome("create", "Todo", Uncertain),
                outcome("edit", "Draft", NotApplied),
            ]
        );
        assert_no_undo(&reopened).await;
        assert_eq!(note_on_disk(dir.path(), "Todo").unwrap(), "milk");
    })
    .await;
}

// Codex B3: a note that cannot be read proves nothing; it is not a delete that never ran.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_note_is_could_not_tell() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("Old", "bye")],
            &[],
            json!([{"op": "delete", "id": "Old"}]),
        )
        .await;
        std::fs::write(note_path(dir.path(), "Old"), [0xff, 0xfe, 0x00]).unwrap();

        let reopened = reopen(dir.path(), &saved[0]);
        assert_eq!(outcomes(&reopened), [outcome("delete", "Old", Uncertain)]);
    })
    .await;
}
