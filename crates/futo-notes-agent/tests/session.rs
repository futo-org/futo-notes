//! The seam tests: `AgentSession` against a real temp vault and a scripted
//! stand-in for OpenRouter.
#[allow(dead_code)]
mod common;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{
    AgentError, AgentEvent, FailureKind, Phase, ReplyEnd, RunEnd, TranscriptItem,
};
use serde_json::{json, Value};

async fn within_20s<F: Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

fn is_finished(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Finished { .. })
}

fn proposal_script(call_id: &str, operations: Value) -> Script {
    let arguments = json!({"summary": "tidy", "operations": operations}).to_string();
    tool_call(call_id, "propose_changes", &[&arguments])
}

/// The content of the `role: tool` message answering `call_id` in a request body.
fn tool_message(request: &Value, call_id: &str) -> String {
    let message = request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool" && m["tool_call_id"] == call_id)
        .unwrap_or_else(|| panic!("no tool message for {call_id}"));
    message["content"].as_str().unwrap().to_owned()
}

fn draft_old_operations() -> Value {
    json!([
        {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
        {"op": "delete", "id": "Old"},
        {"op": "create", "title": "New", "folder": "Ideas", "content": "fresh"},
    ])
}

fn is_proposal(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::ProposalAwaitingApproval { .. })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tool_call_arguments_split_across_chunks_with_keepalives_are_assembled() {
    within_20s(async {
        let (_dir, store) = vault(&[("Hello", "hi there")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\"", ":\"Hel", "lo\"}"]),
            text_reply(&["It says ", "hi."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("what does Hello say?".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let started = events
            .iter()
            .position(|e| {
                *e == AgentEvent::ToolCallStarted {
                    call_id: "call_1".into(),
                    name: "read_note".into(),
                    arguments: "{\"id\":\"Hello\"}".into(),
                }
            })
            .expect("ToolCallStarted");
        let finished = events
            .iter()
            .position(|e| {
                matches!(e, AgentEvent::ToolCallFinished { call_id, result }
                    if call_id == "call_1" && result.contains("hi there"))
            })
            .expect("ToolCallFinished with the note text");
        assert!(started < finished);
        let usages = events.iter().filter(|e| matches!(e, AgentEvent::Usage(_)));
        assert_eq!(usages.count(), 2);
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ReplyText { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "It says hi.");
        assert_eq!(
            events.last(),
            Some(&AgentEvent::Finished {
                end: RunEnd::Completed
            })
        );

        let requests = stand.requests();
        assert_eq!(
            requests[0]["provider"],
            json!({"zdr": true, "data_collection": "deny", "require_parameters": true})
        );
        let messages = requests[1]["messages"].as_array().unwrap();
        let assistant = messages
            .iter()
            .find(|m| m["role"] == "assistant" && m["tool_calls"].is_array())
            .expect("the assistant tool call is sent back");
        assert_eq!(assistant["tool_calls"][0]["id"], "call_1");
        assert_eq!(assistant["tool_calls"][0]["function"]["name"], "read_note");
        assert_eq!(
            assistant["tool_calls"][0]["function"]["arguments"],
            "{\"id\":\"Hello\"}"
        );
        assert!(tool_message(&requests[1], "call_1").contains("hi there"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_error_inside_a_successful_stream_fails_the_run() {
    within_20s(async {
        let (_dir, store) = vault(&[]);
        let error = json!({
            "error": {"code": 502, "message": "Provider disconnected unexpectedly",
                      "metadata": {"error_type": "provider_unavailable"}},
            "choices": [{"index": 0, "delta": {"content": ""}, "finish_reason": "error"}],
        })
        .to_string();
        let stand = stand(vec![
            script(vec![chunk(json!({"content": "Par"}), None), sse(&error)]),
            text_reply(&["ok"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("hello".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let failure = events
            .iter()
            .find_map(|e| match e {
                AgentEvent::Error(failure) => Some(failure.clone()),
                _ => None,
            })
            .expect("an Error event");
        assert_eq!(failure.kind, FailureKind::Provider);
        assert_eq!(failure.status, Some(502));
        assert!(failure
            .detail
            .contains("Provider disconnected unexpectedly"));
        assert_eq!(
            events.last(),
            Some(&AgentEvent::Finished {
                end: RunEnd::Failed
            })
        );
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::Usage(_))));

        let exported: Value = serde_json::from_str(&session.export()).unwrap();
        let history = exported["history"].as_array().unwrap();
        assert!(history.iter().all(|m| m["role"] != "assistant"));

        session.resume().unwrap();
        recorder.wait_for_nth(2, is_finished).await;
        let requests = stand.requests();
        assert_eq!(requests.len(), 2);
        let messages = requests[1]["messages"].as_array().unwrap();
        assert_eq!(messages.last().unwrap()["role"], "user");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approved_proposal_changes_the_vault_and_reports_mutations() {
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
        let awaiting = recorder.wait_for(is_proposal).await;
        let AgentEvent::ProposalAwaitingApproval { proposal } = awaiting else {
            unreachable!()
        };
        assert_eq!(proposal.operations.len(), 3);
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());

        session.approve().unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let mut mutations = Vec::new();
        for event in &events {
            if let AgentEvent::ProposalApplied {
                mutations: m,
                applied,
                total,
                failure,
                ..
            } = event
            {
                assert_eq!((*applied, *total, failure.as_deref()), (3, 3, None));
                mutations.extend(m.clone());
            }
        }
        assert!(mutations
            .iter()
            .any(|m| m.removed.iter().any(|id| id == "Old")));
        let upserted: Vec<&str> = mutations
            .iter()
            .flat_map(|m| m.upserted.iter().map(|u| u.note.id.as_str()))
            .collect();
        assert!(upserted.contains(&"Draft"));
        assert!(upserted.contains(&"Ideas/New"));

        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
        assert!(note_on_disk(dir.path(), "Old").is_none());
        assert_eq!(note_on_disk(dir.path(), "Ideas/New").unwrap(), "fresh");
        assert!(tool_message(&stand.requests()[2], "call_2").contains("\"status\":\"applied\""));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_proposal_leaves_the_vault_and_sends_the_reason() {
    within_20s(async {
        let (dir, store) = vault(&[("Draft", "one two"), ("Old", "bye")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
            proposal_script("call_2", draft_old_operations()),
            text_reply(&["Understood."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("tidy up".into()).unwrap();
        recorder.wait_for(is_proposal).await;
        session.reject(Some("keep Old".into())).unwrap();
        recorder.wait_for(is_finished).await;

        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert_eq!(note_on_disk(dir.path(), "Old").unwrap(), "bye");
        assert!(note_on_disk(dir.path(), "Ideas/New").is_none());
        let result = tool_message(&stand.requests()[2], "call_2");
        assert!(result.contains("rejected"));
        assert!(result.contains("keep Old"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_whose_find_is_missing_or_ambiguous_is_refused() {
    for (find, expected) in [("a", "occurs 2 times"), ("zzz", "does not occur")] {
        within_20s(async {
            let (dir, store) = vault(&[("Draft", "a b a")]);
            let operations = json!([{"op": "edit", "id": "Draft", "find": find, "replace": "x"}]);
            let stand = stand(vec![
                tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
                proposal_script("call_2", operations),
                text_reply(&["Sorry."]),
            ])
            .await;
            let recorder = Arc::new(Recorder::default());
            let session = session(store, &stand, recorder.clone());

            session.send("edit it".into()).unwrap();
            recorder.wait_for(is_finished).await;

            let events = recorder.all();
            assert!(!events.iter().any(is_proposal));
            let result = events
                .iter()
                .find_map(|e| match e {
                    AgentEvent::ToolCallFinished { call_id, result } if call_id == "call_2" => {
                        Some(result.clone())
                    }
                    _ => None,
                })
                .expect("the proposal call finishes");
            assert!(result.contains("invalid"), "{result}");
            assert!(result.contains(expected), "{result}");
            assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "a b a");
            let sent = tool_message(&stand.requests()[2], "call_2");
            assert!(
                sent.contains("invalid") && sent.contains(expected),
                "{sent}"
            );
        })
        .await;
    }
}

/// Runs a three-operation proposal through approval; returns the finished session.
async fn applied_session(
    files: &[(&str, &str)],
    operations: Value,
) -> (
    tempfile::TempDir,
    Arc<futo_notes_store::LocalNoteStore>,
    futo_notes_agent::AgentSession,
) {
    let (dir, store) = vault(files);
    let stand = stand(vec![
        tool_call("call_1", "read_note", &["{\"id\":\"Draft\"}"]),
        proposal_script("call_2", operations),
        text_reply(&["Done."]),
    ])
    .await;
    let recorder = Arc::new(Recorder::default());
    let session = session(store.clone(), &stand, recorder.clone());
    session.send("tidy up".into()).unwrap();
    recorder.wait_for(is_proposal).await;
    session.approve().unwrap();
    recorder.wait_for(is_finished).await;
    (dir, store, session)
}

async fn undo(
    session: &futo_notes_agent::AgentSession,
    id: &'static str,
) -> Result<futo_notes_agent::UndoReport, AgentError> {
    let session = session.clone();
    tokio::task::spawn_blocking(move || session.undo(id))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_reverses_an_applied_proposal_and_brings_a_deleted_note_back() {
    within_20s(async {
        let operations = json!([
            {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
            {"op": "delete", "id": "Archive/Old"},
            {"op": "create", "title": "New", "content": "fresh"},
        ]);
        let (dir, _store, session) =
            applied_session(&[("Archive/Old", "bye"), ("Draft", "one two")], operations).await;
        assert!(note_on_disk(dir.path(), "Archive/Old").is_none());
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
        assert_eq!(note_on_disk(dir.path(), "New").unwrap(), "fresh");

        let report = undo(&session, "p1").await.unwrap();
        assert!(report.skipped.is_empty());
        assert_eq!(report.undone.len(), 3);
        assert_eq!(note_on_disk(dir.path(), "Archive/Old").unwrap(), "bye");
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one two");
        assert!(note_on_disk(dir.path(), "New").is_none());

        assert_eq!(
            undo(&session, "p1").await.unwrap_err(),
            AgentError::NotUndoable
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_skips_a_note_changed_after_the_agent_wrote_it() {
    within_20s(async {
        let operations = json!([
            {"op": "edit", "id": "Draft", "find": "two", "replace": "three"},
            {"op": "create", "title": "New", "content": "fresh"},
        ]);
        let (dir, store, session) = applied_session(&[("Draft", "one two")], operations).await;
        store.write("Draft", "changed by hand", None).unwrap();

        let report = undo(&session, "p1").await.unwrap();
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].id, "Draft");
        assert!(note_on_disk(dir.path(), "New").is_none());
        assert_eq!(
            note_on_disk(dir.path(), "Draft").unwrap(),
            "changed by hand"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_mid_stream_ends_the_run_and_keeps_the_history_sendable() {
    within_20s(async {
        let (_dir, store) = vault(&[]);
        let stand = stand(vec![
            Script {
                status: 200,
                steps: vec![
                    Step::Send(chunk(json!({"content": "Hel"}), None)),
                    Step::Hold,
                ],
            },
            text_reply(&["ok"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("first".into()).unwrap();
        recorder
            .wait_for(|e| matches!(e, AgentEvent::ReplyText { delta } if delta == "Hel"))
            .await;
        session.stop(false);
        let stopped = tokio::time::timeout(Duration::from_secs(2), recorder.wait_for(is_finished))
            .await
            .expect("Finished within 2 s of stop");
        assert_eq!(
            stopped,
            AgentEvent::Finished {
                end: RunEnd::Stopped
            }
        );
        wait_phase(&session, Phase::Idle).await;
        tokio::time::timeout(Duration::from_secs(2), stand.wait_closed())
            .await
            .expect("the stand sees the connection close");

        session.send("again".into()).unwrap();
        recorder.wait_for_nth(2, is_finished).await;

        let requests = stand.requests();
        let sent: Vec<(&str, &str)> = requests[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] != "system")
            .map(|m| (m["role"].as_str().unwrap(), m["content"].as_str().unwrap()))
            .collect();
        assert_eq!(sent, [("user", "first"), ("user", "again")]);
        assert!(session.transcript().iter().any(|item| matches!(
            item,
            TranscriptItem::Reply {
                end: ReplyEnd::Stopped,
                ..
            }
        )));
    })
    .await;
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
        recorder
            .fail_save
            .store(true, std::sync::atomic::Ordering::SeqCst);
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
        recorder
            .fail_save
            .store(false, std::sync::atomic::Ordering::SeqCst);
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;
        assert_eq!(note_on_disk(dir.path(), "Draft").unwrap(), "one three");
    })
    .await;
}
