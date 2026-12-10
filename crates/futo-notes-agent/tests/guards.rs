//! Seam tests for what the agent may read and how a proposal lands: `AgentSession`
//! against a real temp vault and the scripted OpenRouter stand-in.
#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::AgentEvent;
use serde_json::json;

async fn within_20s<F: std::future::Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

fn is_finished(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Finished { .. })
}

fn tool_result(events: &[AgentEvent], id: &str) -> String {
    events
        .iter()
        .find_map(|e| match e {
            AgentEvent::ToolCallFinished { call_id, result } if call_id == id => {
                Some(result.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {id}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_note_answers_only_a_listed_note_by_its_exact_id() {
    within_20s(async {
        let (_dir, store) = vault(&[("Plan", "alpha"), (".private/journal", "secret words")]);
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\".private/journal\"}"]),
            tool_call("call_2", "read_note", &["{\"id\":\"plan\"}"]),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("read them".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let hidden = tool_result(&events, "call_1");
        assert!(!hidden.contains("secret"), "{hidden}");
        assert!(hidden.contains("no note with id"), "{hidden}");
        let wrong_case = tool_result(&events, "call_2");
        assert!(!wrong_case.contains("\"id\":\"plan\""), "{wrong_case}");
        assert!(!session.export().contains("secret words"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rename_and_an_edit_of_a_note_linking_to_it_both_apply_and_undo() {
    within_20s(async {
        let (dir, store) = vault(&[("A", "See [[B]] here.\nline two\n"), ("B", "bee\n")]);
        let operations = json!([
            {"op": "rename", "id": "B", "title": "C"},
            {"op": "edit", "id": "A", "find": "line two", "replace": "line 2"},
        ]);
        let arguments = json!({"summary": "rename", "operations": operations}).to_string();
        let stand = stand(vec![
            tool_call("call_1", "read_note", &["{\"id\":\"A\"}"]),
            tool_call("call_2", "propose_changes", &[&arguments]),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());

        session.send("rename B to C".into()).unwrap();
        recorder
            .wait_for(|e| matches!(e, AgentEvent::ProposalAwaitingApproval { .. }))
            .await;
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
        assert_eq!(applied, (2, 2, None));
        assert_eq!(
            note_on_disk(dir.path(), "A").unwrap(),
            "See [[C]] here.\nline 2\n"
        );
        assert_eq!(note_on_disk(dir.path(), "C").unwrap(), "bee\n");

        let undoing = session.clone();
        let report = tokio::task::spawn_blocking(move || undoing.undo("p1"))
            .await
            .unwrap()
            .unwrap();
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(
            note_on_disk(dir.path(), "A").unwrap(),
            "See [[B]] here.\nline two\n"
        );
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "bee\n");
        assert!(note_on_disk(dir.path(), "C").is_none());
    })
    .await;
}
