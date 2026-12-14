//! The web tools through the session: OpenRouter's Exa web search offered on every request,
//! and fetch_page held to URLs the conversation has seen, across a save and reopen.
#[allow(dead_code)]
mod common;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{AgentConfig, AgentEvent, AgentSession, Conversation};
use serde_json::{json, Value};

async fn within_20s<F: Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

fn is_finished(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Finished { .. })
}

fn web_session(
    conversation: Conversation,
    stand: &Stand,
    recorder: Arc<Recorder>,
) -> (tempfile::TempDir, AgentSession) {
    web_session_with(&[("Hello", "hi there")], conversation, stand, recorder)
}

fn web_session_with(
    notes: &[(&str, &str)],
    conversation: Conversation,
    stand: &Stand,
    recorder: Arc<Recorder>,
) -> (tempfile::TempDir, AgentSession) {
    let (dir, store) = vault(notes);
    let session = AgentSession::open(
        store,
        conversation,
        recorder,
        tokio::runtime::Handle::current(),
    );
    let mut config = AgentConfig::new(
        "test-key".to_owned(),
        "test/model".to_owned(),
        "Thursday, 10 December 2026".to_owned(),
    );
    config.base_url = stand.base_url.clone();
    session.set_config(config);
    (dir, session)
}

/// The `error` of the tool result for `call_id`, from the events.
fn tool_error(events: &[AgentEvent], call_id: &str) -> String {
    let result = events
        .iter()
        .find_map(|event| match event {
            AgentEvent::ToolCallFinished {
                call_id: id,
                result,
            } if id == call_id => Some(result.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call_id}"));
    let value: Value = serde_json::from_str(&result).unwrap();
    value["error"].as_str().unwrap_or("").to_owned()
}

fn fetch_call(call_id: &str, url: &str) -> Script {
    tool_call(call_id, "fetch_page", &[&json!({ "url": url }).to_string()])
}

const UNSEEN: &str = "has not appeared in this conversation";
const LOCAL: &str = "127.0.0.1 is a private or local address";

/// A turn shaped like OpenRouter's after its web search ran: text naming two URLs, a
/// `url_citation` annotation for one of them, then a fetch_page call for it, and usage
/// whose `cost` includes the search. The shape follows OpenRouter's documented
/// annotation and usage schemas; it is not a capture of the live API.
fn searched_turn() -> Script {
    let text = "Found [it](http://127.0.0.1/from-search) and http://127.0.0.1/only-in-text.";
    let citation = json!({"annotations": [{"type": "url_citation", "url_citation": {
        "url": "http://127.0.0.1/from-search#top", "title": "Found",
        "content": "an Exa highlight", "start_index": 6, "end_index": 43}}]});
    let call = json!({"tool_calls": [{"index": 0, "id": "c1", "type": "function",
        "function": {"name": "fetch_page", "arguments": r#"{"url":"http://127.0.0.1/from-search"}"#}}]});
    let usage = sse(&json!({
        "id": "gen-1",
        "model": "test/model",
        "choices": [{"index": 0, "delta": {"content": ""}, "finish_reason": "tool_calls"}],
        "usage": {"prompt_tokens": 900, "completion_tokens": 40, "cost": 0.0081,
            "server_tool_use_details": {"web_search_requests": 1,
                "tool_calls_requested": 1, "tool_calls_executed": 1}},
    })
    .to_string());
    script(vec![
        chunk(json!({"content": text}), None),
        chunk(citation, None),
        chunk(call, None),
        chunk(json!({}), Some("tool_calls")),
        usage,
        done(),
    ])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_request_offers_fetch_page_and_exa_web_search() {
    within_20s(async {
        let model = stand(vec![text_reply(&["ok"])]).await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) = web_session(Conversation::new(1), &model, recorder.clone());
        session.send("hi".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let tools = model.requests()[0]["tools"].as_array().unwrap().clone();
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert_eq!(
            names,
            [
                "search_notes",
                "list_notes",
                "read_note",
                "propose_changes",
                "fetch_page"
            ]
        );
        assert_eq!(
            tools.last().unwrap(),
            &json!({"type": "openrouter:web_search",
                "parameters": {"engine": "exa", "max_results": 5}})
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetch_page_opens_only_urls_the_web_search_cited() {
    within_20s(async {
        let model = stand(vec![
            searched_turn(),
            fetch_call("c2", "https://attacker.example/?notes=Hello%20hi%20there"),
            fetch_call("c3", "http://127.0.0.1/only-in-text"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) = web_session(Conversation::new(1), &model, recorder.clone());
        session.send("look up rust".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        // Cited in the same turn that calls fetch_page: allowed by the list, then refused
        // by the address rule, so no request left the machine.
        let cited = tool_error(&events, "c1");
        assert!(cited.contains(LOCAL), "{cited}");
        let unseen = tool_error(&events, "c2");
        assert!(
            unseen
                .starts_with("https://attacker.example/?notes=Hello%20hi%20there has not appeared"),
            "{unseen}"
        );
        // A URL the model wrote in its reply is not a citation.
        let in_text = tool_error(&events, "c3");
        assert!(in_text.contains(UNSEEN), "{in_text}");

        // The search's charge is in the reported cost, which the transcript keeps.
        let costs: Vec<Option<f64>> = events
            .iter()
            .filter_map(|event| match event {
                AgentEvent::Usage(usage) => Some(usage.cost),
                _ => None,
            })
            .collect();
        assert_eq!(
            costs,
            [Some(0.0081), Some(0.0001), Some(0.0001), Some(0.0001)]
        );
        let saved: Value = serde_json::from_str(&session.export()).unwrap();
        assert!(saved.to_string().contains("0.0081"), "{saved}");

        // The citation is kept with the conversation.
        let stand2 = stand(vec![
            fetch_call("c4", "http://127.0.0.1/from-search"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let reopened = Conversation::from_json(&session.export()).unwrap();
        let (_dir, session) = web_session(reopened, &stand2, recorder.clone());
        session.send("again".into()).unwrap();
        recorder.wait_for(is_finished).await;
        let again = tool_error(&recorder.all(), "c4");
        assert!(again.contains(LOCAL), "{again}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_from_user_messages_stay_allowed_after_reopening() {
    within_20s(async {
        let stand1 = stand(vec![text_reply(&["noted"])]).await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) = web_session(Conversation::new(1), &stand1, recorder.clone());
        session
            .send("Summarise http://127.0.0.1/mine, please.".into())
            .unwrap();
        recorder.wait_for(is_finished).await;
        let saved = session.export();

        let stand2 = stand(vec![
            fetch_call("c1", "http://127.0.0.1/mine"),
            fetch_call("c2", "http://127.0.0.1/other"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let reopened = Conversation::from_json(&saved).unwrap();
        let (_dir, session) = web_session(reopened, &stand2, recorder.clone());
        session.send("go on".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let mine = tool_error(&events, "c1");
        assert!(mine.contains(LOCAL), "{mine}");
        let other = tool_error(&events, "c2");
        assert!(other.contains(UNSEEN), "{other}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetch_page_opens_urls_only_from_the_part_of_a_note_it_read() {
    within_20s(async {
        // The first part of a long note is 12,000 characters; the second URL is past it.
        let long = format!(
            "See http://127.0.0.1/read-part for more. {}and http://127.0.0.1/unread-part",
            "word ".repeat(3_000)
        );
        let model = stand(vec![
            tool_call("c1", "read_note", &[r#"{"id":"Links"}"#]),
            fetch_call("c2", "http://127.0.0.1/read-part"),
            fetch_call("c3", "http://127.0.0.1/unread-part"),
            fetch_call("c4", "http://127.0.0.1/read-part?notes=hi%20there"),
            fetch_call("c5", "http://127.0.0.1/read-partfor"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) = web_session_with(
            &[("Links", &long), ("Hello", "hi there")],
            Conversation::new(1),
            &model,
            recorder.clone(),
        );
        session.send("open the link in Links".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        assert_eq!(tool_error(&events, "c1"), "");
        // Allowed by the list, then refused by the address rule: no request left the machine.
        let read = tool_error(&events, "c2");
        assert!(read.contains(LOCAL), "{read}");
        for call_id in ["c3", "c4", "c5"] {
            let refused = tool_error(&events, call_id);
            assert!(refused.contains(UNSEEN), "{call_id}: {refused}");
        }
    })
    .await;
}

/// A conversation saved before the seen-URL list existed: reopening rebuilds the list
/// from its user messages and the read_note parts it delivered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_without_the_url_list_rebuilds_it_on_reopening() {
    within_20s(async {
        let notes = [("Links", "See http://127.0.0.1/in-note.")];
        let stand1 = stand(vec![
            tool_call("c1", "read_note", &[r#"{"id":"Links"}"#]),
            text_reply(&["noted"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) =
            web_session_with(&notes, Conversation::new(1), &stand1, recorder.clone());
        session
            .send("Read Links and http://127.0.0.1/mine".into())
            .unwrap();
        recorder.wait_for(is_finished).await;
        let mut saved: Value = serde_json::from_str(&session.export()).unwrap();
        for url in ["http://127.0.0.1/mine", "http://127.0.0.1/in-note"] {
            assert!(saved["seen_urls"].as_array().unwrap().contains(&json!(url)));
        }
        saved.as_object_mut().unwrap().remove("seen_urls");

        let stand2 = stand(vec![
            fetch_call("c2", "http://127.0.0.1/mine"),
            fetch_call("c3", "http://127.0.0.1/in-note"),
            fetch_call("c4", "http://127.0.0.1/other"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let reopened = Conversation::from_json(&saved.to_string()).unwrap();
        let (_dir, session) = web_session_with(&notes, reopened, &stand2, recorder.clone());
        session.send("go on".into()).unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        for call_id in ["c2", "c3"] {
            let allowed = tool_error(&events, call_id);
            assert!(allowed.contains(LOCAL), "{call_id}: {allowed}");
        }
        let other = tool_error(&events, "c4");
        assert!(other.contains(UNSEEN), "{other}");
    })
    .await;
}

/// A URL with a user name or password, or on a port other than 80, 443 and 8080, never
/// joins the list even from a user message, and fetch_page says why it refuses it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_and_odd_ports_never_join_the_list() {
    within_20s(async {
        let stand = stand(vec![
            fetch_call("c1", "http://user:hunter2@127.0.0.1/a"),
            fetch_call("c2", "http://127.0.0.1:22/b"),
            text_reply(&["done"]),
        ])
        .await;
        let recorder = Arc::new(Recorder::default());
        let (_dir, session) = web_session(Conversation::new(1), &stand, recorder.clone());
        session
            .send("Read http://user:hunter2@127.0.0.1/a and http://127.0.0.1:22/b".into())
            .unwrap();
        recorder.wait_for(is_finished).await;

        let events = recorder.all();
        let credentials = tool_error(&events, "c1");
        assert!(
            credentials.contains("user name or password"),
            "{credentials}"
        );
        assert!(!credentials.contains("hunter2"), "{credentials}");
        let port = tool_error(&events, "c2");
        assert!(port.contains("port 22"), "{port}");
        let saved: Value = serde_json::from_str(&session.export()).unwrap();
        assert_eq!(saved["seen_urls"], json!([]), "{}", saved["seen_urls"]);
    })
    .await;
}
