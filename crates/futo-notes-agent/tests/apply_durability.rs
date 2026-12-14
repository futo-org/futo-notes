//! What an apply leaves behind when it cannot finish normally: a save-before-apply that
//! failed, and a run interrupted while it applied.
#[allow(dead_code)]
mod common;

use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{
    AgentEvent, AgentSession, Conversation, Phase, ReplyEnd, RunEnd, TranscriptItem,
};
use futo_notes_store::LocalNoteStore;
use serde_json::{json, Value};

async fn within_20s<F: Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

fn is_finished(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Finished { .. })
}

fn is_proposal(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::ProposalAwaitingApproval { .. })
}

fn proposal_script(call_id: &str, operations: Value) -> Script {
    let arguments = json!({"summary": "tidy", "operations": operations}).to_string();
    tool_call(call_id, "propose_changes", &[&arguments])
}

fn draft_old_operations() -> Value {
    json!([
        {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
        {"op": "delete", "id": "Old"},
        {"op": "create", "title": "New", "folder": "Ideas", "content": "fresh"},
    ])
}

// Codex B1: when the conversation cannot be saved before applying, no note changes, the
// proposal keeps waiting for approval, and the failure is reported.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_save_before_apply_changes_no_note_and_keeps_the_proposal() {
    within_20s(async {
        let (dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
            proposal_script("call_2", draft_old_operations()),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        recorder.fail_save.store(true, Ordering::SeqCst);
        session.approve().unwrap();

        let AgentEvent::Error(failure) = recorder
            .wait_for(|e| matches!(e, AgentEvent::Error(_)))
            .await
        else {
            unreachable!()
        };
        assert!(failure.detail.contains("no space left"), "{failure:?}");
        wait_phase(&session, Phase::AwaitingApproval).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
        assert!(!recorder.all().iter().any(|e| matches!(
            e,
            AgentEvent::ProposalApplied { .. } | AgentEvent::Finished { .. }
        )));

        // The disk has room again: the same proposal applies.
        recorder.fail_save.store(false, Ordering::SeqCst);
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
    })
    .await;
}

// Codex M12: a run interrupted between replies (here, while applying) records an
// Interrupted reply in the conversation itself, so Retry survives reopening.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_interrupted_between_replies_saves_an_interrupted_marker() {
    within_20s(async {
        let (dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
            proposal_script("call_2", draft_old_operations()),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        recorder.save_delay_ms.store(300, Ordering::SeqCst);
        session.approve().unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        session.stop(true);
        let finished = recorder.wait_for(is_finished).await;
        assert_eq!(
            finished,
            AgentEvent::Finished {
                end: RunEnd::Interrupted
            }
        );

        let reopened = AgentSession::open(
            Arc::new(LocalNoteStore::new(dir.path().to_path_buf())),
            Conversation::from_json(&session.export()).unwrap(),
            Arc::new(Recorder::default()),
            tokio::runtime::Handle::current(),
        );
        assert!(
            matches!(
                reopened.transcript().last(),
                Some(TranscriptItem::Reply {
                    end: ReplyEnd::Interrupted,
                    ..
                })
            ),
            "{:?}",
            reopened.transcript().last()
        );
    })
    .await;
}

// Opus m4: a save after an operation landed fails: the apply stops there, reports it, and
// what landed keeps its undo.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_progress_save_stops_the_apply_after_what_landed() {
    within_20s(async {
        let (dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
            proposal_script("call_2", draft_old_operations()),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        // The save before the apply and the one after the edit are written; then the disk fills.
        *recorder.saves_left.lock().unwrap() = Some(2);
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;

        let applied = recorder
            .all()
            .into_iter()
            .find_map(|e| match e {
                AgentEvent::ProposalApplied {
                    applied,
                    total,
                    failure,
                    ..
                } => Some((applied, total, failure)),
                _ => None,
            })
            .expect("ProposalApplied");
        assert_eq!((applied.0, applied.1), (2, 3), "{applied:?}");
        assert!(
            applied.2.as_deref().unwrap_or("").contains("no space left"),
            "{applied:?}"
        );
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
        assert!(note_on_disk(dir.path(), "Old").is_none());
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());

        let undoing = session.clone();
        let report = tokio::task::spawn_blocking(move || undoing.undo("p1"))
            .await
            .unwrap()
            .unwrap();
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
    })
    .await;
}

fn applied_event(recorder: &Recorder) -> (u32, u32, Option<String>) {
    recorder
        .all()
        .into_iter()
        .find_map(|e| match e {
            AgentEvent::ProposalApplied {
                applied,
                total,
                failure,
                ..
            } => Some((applied, total, failure)),
            _ => None,
        })
        .expect("ProposalApplied")
}

fn landed_in(json: &str) -> Option<u64> {
    let value: Value = serde_json::from_str(json).unwrap();
    value["proposals"][0]["landed_steps"]
        .as_array()
        .map(|steps| steps.len() as u64)
}

// Codex round 3 blocker 2: the save after the last operation fails. The apply reports it
// rather than finishing as if the progress were safe, and the run ends there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_save_after_the_last_operation_is_reported() {
    within_20s(async {
        let (dir, store) = vault(&[("Old", "bye")]);
        let stand = stand(vec![
            proposal_script("call_1", json!([{"op": "delete", "id": "Old"}])),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        *recorder.saves_left.lock().unwrap() = Some(1);
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;

        let (applied, total, failure) = applied_event(&recorder);
        assert_eq!((applied, total), (1, 1));
        let failure = failure.expect("the failed save is reported");
        assert!(failure.contains("no space left"), "{failure}");
        assert!(note_on_disk(dir.path(), "Old").is_none());
        // The run stopped: the model was not called again.
        assert!(!session.export().contains("Done."));
    })
    .await;
}

// Codex round 3 blocker 1: a shell saving the live conversation while a proposal applies
// (backgrounding, closing) keeps the count the apply's own last save recorded.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_export_during_the_apply_carries_the_operations_landed() {
    within_20s(async {
        let (_dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
            proposal_script("call_2", draft_old_operations()),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        recorder.save_delay_ms.store(300, Ordering::SeqCst);
        session.approve().unwrap();
        // The save after the first operation has been written; the second is under way.
        while recorder.saved().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let exported = session.export();
        assert_eq!(session.phase(), Phase::Applying);
        assert!(landed_in(&exported).is_some_and(|n| n >= 1), "{exported}");
        recorder.wait_for(is_finished).await;
        assert_eq!(landed_in(&session.export()), None);
    })
    .await;
}
