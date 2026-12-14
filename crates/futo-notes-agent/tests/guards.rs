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

/// Reads `reads` (tool calls in order), proposes `operations`, approves, waits for the end.
async fn approved(
    files: &[(&str, &str)],
    reads: &[&str],
    operations: serde_json::Value,
) -> (
    tempfile::TempDir,
    futo_notes_agent::AgentSession,
    Arc<Recorder>,
) {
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
    let first = recorder
        .wait_for(|e| {
            matches!(
                e,
                AgentEvent::ProposalAwaitingApproval { .. } | AgentEvent::Finished { .. }
            )
        })
        .await;
    if matches!(first, AgentEvent::ProposalAwaitingApproval { .. }) {
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;
    }
    // Keep the stand alive for the session's lifetime.
    std::mem::forget(stand);
    (dir, session, recorder)
}

async fn undo_p1(session: &futo_notes_agent::AgentSession) -> futo_notes_agent::UndoReport {
    let undoing = session.clone();
    tokio::task::spawn_blocking(move || undoing.undo("p1"))
        .await
        .unwrap()
        .unwrap()
}

// Opus M1: undoing a rename must not relink a link the user wrote to the new name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undoing_a_rename_leaves_unrelated_links_to_the_new_name_alone() {
    within_20s(async {
        let original = "see [[A]] and a planned [[A2]]";
        let (dir, session, _) = approved(
            &[("A", "aye"), ("B", original)],
            &["{\"id\":\"B\"}"],
            json!([
                {"op": "edit", "id": "B", "find": "planned", "replace": "future"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        assert_eq!(
            note_on_disk(dir.path(), "B").unwrap(),
            "see [[A2]] and a future [[A2]]"
        );

        let report = undo_p1(&session).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), original);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "aye");
        assert!(note_on_disk(dir.path(), "A2").is_none());
    })
    .await;
}

// Codex M5: a shorthand link rewritten to a folder-qualified destination undoes exactly.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_and_a_rename_into_a_folder_undo_cleanly() {
    within_20s(async {
        let original = "See [[B]] here.\nline two\n";
        let (dir, session, _) = approved(
            &[("A", original), ("Projects/B", "bee\n")],
            &["{\"id\":\"A\"}"],
            json!([
                {"op": "edit", "id": "A", "find": "line two", "replace": "line 2"},
                {"op": "move", "id": "Projects/B", "folder": "Archive"},
            ]),
        )
        .await;
        assert_eq!(note_on_disk(dir.path(), "Archive/B").unwrap(), "bee\n");

        let report = undo_p1(&session).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), original);
        assert_eq!(note_on_disk(dir.path(), "Projects/B").unwrap(), "bee\n");
        assert!(note_on_disk(dir.path(), "Archive/B").is_none());
    })
    .await;
}

fn proposal_errors(recorder: &Recorder) -> String {
    tool_result(&recorder.all(), "propose")
}

// Codex M1: approving a move of an unread note does not count as reading it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moving_an_unread_note_does_not_let_the_agent_edit_it_unread() {
    within_20s(async {
        let (dir, store) = vault(&[("Plan", "secret plan")]);
        let first = json!({"summary": "move", "operations": [
            {"op": "move", "id": "Plan", "folder": "Work"}]})
        .to_string();
        let second = json!({"summary": "edit", "operations": [
            {"op": "edit", "id": "Work/Plan", "find": "secret", "replace": "public"}]})
        .to_string();
        let stand = stand(vec![
            tool_call("propose", "propose_changes", &[&first]),
            tool_call("edit", "propose_changes", &[&second]),
            text_reply(&["Done."]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("go".into()).unwrap();
        recorder
            .wait_for(|e| matches!(e, AgentEvent::ProposalAwaitingApproval { .. }))
            .await;
        session.approve().unwrap();
        recorder.wait_for(is_finished).await;

        let refused = tool_result(&recorder.all(), "edit");
        assert!(refused.contains("not read this note"), "{refused}");
        assert_eq!(
            note_on_disk(dir.path(), "Work/Plan").unwrap(),
            "secret plan"
        );
    })
    .await;
}

// Codex M1: a read past the end delivers nothing and grants nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_end_does_not_count_as_reading_the_note() {
    within_20s(async {
        let (_dir, _session, recorder) = approved(
            &[("Plan", "secret plan")],
            &["{\"id\":\"Plan\",\"offset\":500}"],
            json!([{"op": "edit", "id": "Plan", "find": "secret", "replace": "public"}]),
        )
        .await;
        let refused = proposal_errors(&recorder);
        assert!(refused.contains("not read this note"), "{refused}");
    })
    .await;
}

// Codex M1: of a long note, only the delivered part can be edited.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_delivered_part_of_a_long_note_can_be_edited() {
    within_20s(async {
        let long = format!("start marker\n{}\nend marker\n", "x".repeat(30_000));
        let (_dir, _session, recorder) = approved(
            &[("Long", &long)],
            &["{\"id\":\"Long\"}"],
            json!([{"op": "edit", "id": "Long", "find": "end marker", "replace": "done"}]),
        )
        .await;
        let refused = proposal_errors(&recorder);
        assert!(refused.contains("not read the part"), "{refused}");

        let (dir, _session, recorder) = approved(
            &[("Long", &long)],
            &["{\"id\":\"Long\"}"],
            json!([{"op": "edit", "id": "Long", "find": "start marker", "replace": "begin"}]),
        )
        .await;
        assert!(
            recorder
                .all()
                .iter()
                .any(|e| matches!(e, AgentEvent::ProposalApplied { .. })),
            "{}",
            proposal_errors(&recorder)
        );
        assert!(note_on_disk(dir.path(), "Long")
            .unwrap()
            .starts_with("begin\n"));
    })
    .await;
}

fn applied_counts(recorder: &Recorder) -> (u32, u32, Option<String>) {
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
        .unwrap_or_else(|| panic!("no ProposalApplied: {}", proposal_errors(recorder)))
}

// Opus N1: a rename relinks a note a later rename in the batch moves; both still land.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renaming_a_note_and_one_that_links_to_it_both_apply_and_undo() {
    within_20s(async {
        let (dir, session, recorder) = approved(
            &[("A", "aye"), ("B", "see [[A]]")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
            ]),
        )
        .await;
        assert_eq!(applied_counts(&recorder), (2, 2, None));
        assert_eq!(note_on_disk(dir.path(), "A2").unwrap(), "aye");
        assert_eq!(note_on_disk(dir.path(), "B2").unwrap(), "see [[A2]]");
        assert!(note_on_disk(dir.path(), "B").is_none());

        let report = undo_p1(&session).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "A").unwrap(), "aye");
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A]]");
        assert!(note_on_disk(dir.path(), "A2").is_none());
        assert!(note_on_disk(dir.path(), "B2").is_none());
    })
    .await;
}

// Opus N1: moving two notes that link each other into one folder moves both.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moving_two_notes_that_link_each_other_moves_both_and_undoes() {
    within_20s(async {
        let (dir, session, recorder) = approved(
            &[("X", "to [[Y]]"), ("Y", "to [[X]]")],
            &[],
            json!([
                {"op": "move", "id": "X", "folder": "P"},
                {"op": "move", "id": "Y", "folder": "P"},
            ]),
        )
        .await;
        assert_eq!(applied_counts(&recorder), (2, 2, None));
        assert!(note_on_disk(dir.path(), "X").is_none());
        assert!(note_on_disk(dir.path(), "Y").is_none());
        let x = note_on_disk(dir.path(), "P/X").unwrap();
        let y = note_on_disk(dir.path(), "P/Y").unwrap();
        assert!(x.starts_with("to [["), "{x}");
        assert!(y.starts_with("to [["), "{y}");

        let report = undo_p1(&session).await;
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(note_on_disk(dir.path(), "X").unwrap(), "to [[Y]]");
        assert_eq!(note_on_disk(dir.path(), "Y").unwrap(), "to [[X]]");
        assert!(note_on_disk(dir.path(), "P/X").is_none());
        assert!(note_on_disk(dir.path(), "P/Y").is_none());
    })
    .await;
}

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
