//! Decoder edge cases from the review: in-stream errors, error termination, and tool-call
//! fragments that cannot be joined safely.
use serde_json::json;

use super::{chunk_error_failure, Decoder};
use crate::FailureKind;

fn decode(frames: &[serde_json::Value]) -> Result<Decoder, crate::Failure> {
    let mut decoder = Decoder::default();
    let mut ignore = |_| {};
    for frame in frames {
        decoder.push(format!("data: {frame}\n\n").as_bytes(), &mut ignore)?;
    }
    decoder.push(b"data: [DONE]\n\n", &mut ignore)?;
    decoder.check_end()?;
    Ok(decoder)
}

fn tool_delta(call: serde_json::Value) -> serde_json::Value {
    json!({"choices": [{"index": 0, "delta": {"tool_calls": [call]}}]})
}

#[test]
fn an_in_stream_error_with_a_string_code_keeps_its_status() {
    let failure = chunk_error_failure(&json!({"code": "429", "message": "slow down"}), "raw");
    assert_eq!(failure.status, Some(429));
    assert_eq!(failure.kind, FailureKind::RateLimited);

    let failure = chunk_error_failure(&json!({"code": "context_length_exceeded"}), "raw");
    assert_eq!(failure.kind, FailureKind::ContextFull);
}

#[test]
fn finish_reason_error_without_an_error_object_is_a_failure() {
    let frames = [
        json!({"choices": [{"index": 0, "delta": {"content": "partial"}}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "error"}]}),
    ];
    let failure = decode(&frames).err().expect("a failure");
    assert_eq!(failure.kind, FailureKind::Provider);
}

// Opus m5: a provider that omits `index` on a single-call stream still gets its call.
#[test]
fn fragments_without_an_index_join_the_one_open_call() {
    let frames = [
        tool_delta(json!({"id": "a", "function": {"name": "read_note", "arguments": "{\"id\""}})),
        tool_delta(json!({"function": {"arguments": ":\"x\"}"}})),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
    ];
    let decoder = decode(&frames).unwrap();
    assert_eq!(decoder.calls.len(), 1);
    assert_eq!(decoder.calls[&0].name, "read_note");
    assert_eq!(decoder.calls[&0].arguments, "{\"id\":\"x\"}");
}

// Opus m5: whole calls without an index, each with its own id, stay separate calls.
#[test]
fn whole_calls_without_an_index_stay_separate() {
    let frames = [
        tool_delta(json!({"id": "a", "function": {"name": "read_note", "arguments": "{}"}})),
        tool_delta(json!({"id": "b", "function": {"name": "list_notes", "arguments": "{}"}})),
    ];
    let decoder = decode(&frames).unwrap();
    assert_eq!(decoder.calls.len(), 2);
    assert_eq!(decoder.calls[&0].id, "a");
    assert_eq!(decoder.calls[&1].id, "b");
}

#[test]
fn a_fragment_without_an_index_or_id_is_refused_when_two_calls_are_open() {
    let frames = [
        tool_delta(
            json!({"index": 0, "id": "a", "function": {"name": "read_note", "arguments": "{"}}),
        ),
        tool_delta(
            json!({"index": 1, "id": "b", "function": {"name": "read_note", "arguments": "{"}}),
        ),
        tool_delta(json!({"function": {"arguments": "}"}})),
    ];
    let failure = decode(&frames).err().expect("a failure");
    assert_eq!(failure.kind, FailureKind::Protocol);
}

#[test]
fn a_tool_call_fragment_naming_another_call_is_refused() {
    let frames = [
        tool_delta(
            json!({"index": 0, "id": "a", "function": {"name": "read_note", "arguments": "{"}}),
        ),
        tool_delta(json!({"index": 0, "id": "b", "function": {"arguments": "}"}})),
    ];
    assert!(decode(&frames).is_err());
    let frames = [
        tool_delta(
            json!({"index": 0, "id": "a", "function": {"name": "read_note", "arguments": "{"}}),
        ),
        tool_delta(json!({"index": 0, "function": {"name": "propose_changes", "arguments": "}"}})),
    ];
    assert!(decode(&frames).is_err());
}

#[test]
fn indexed_fragments_of_one_call_still_join() {
    let frames = [
        tool_delta(
            json!({"index": 0, "id": "a", "function": {"name": "read_note", "arguments": "{\"id\""}}),
        ),
        tool_delta(json!({"index": 0, "id": "a", "function": {"arguments": ":\"x\"}"}})),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
    ];
    let decoder = decode(&frames).unwrap();
    assert_eq!(decoder.calls[&0].arguments, "{\"id\":\"x\"}");
}

// OpenRouter's web search reaches the client as `url_citation` annotations. The documented
// Chat Completions form nests the URL; the Responses form is flat. Both count, normalized
// and once each; other annotation types and non-web URLs do not.
#[test]
fn url_citations_are_collected_from_either_form() {
    let cite = |annotation: serde_json::Value| json!({"choices": [{"index": 0, "delta": {"annotations": [annotation]}}]});
    let frames = [
        json!({"choices": [{"index": 0, "delta": {"content": "See the page."}}]}),
        cite(json!({"type": "url_citation", "url_citation": {
            "url": "https://a.example/one#part", "title": "One", "content": "excerpt"}})),
        cite(json!({"type": "url_citation", "url": "https://b.example/two"})),
        cite(json!({"type": "url_citation", "url_citation": {"url": "https://a.example/one"}})),
        cite(json!({"type": "url_citation", "url_citation": {"url": "javascript:alert(1)"}})),
        cite(json!({"type": "file", "file": {"url": "https://c.example/file"}})),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}),
    ];
    let turn = decode(&frames)
        .unwrap()
        .into_turn("m", std::time::Duration::ZERO);
    assert_eq!(
        turn.cited_urls,
        ["https://a.example/one", "https://b.example/two"]
    );
}

// Server tool charges are part of `usage.cost`; the usage chunk carries them as-is.
#[test]
fn usage_cost_includes_what_the_server_tools_report() {
    let frames = [
        json!({"choices": [{"index": 0, "delta": {"content": "ok"}, "finish_reason": "stop"}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 1200, "completion_tokens": 30, "cost": 0.0093,
                "server_tool_use_details": {"web_search_requests": 1,
                    "tool_calls_requested": 1, "tool_calls_executed": 1}}}),
    ];
    let turn = decode(&frames)
        .unwrap()
        .into_turn("m", std::time::Duration::ZERO);
    assert_eq!(turn.usage.cost, Some(0.0093));
    assert_eq!(turn.usage.prompt_tokens, 1200);
}

// Should OpenRouter echo a server tool call in `tool_calls`, it already ran there: the
// client never runs it or sends it back. The function call beside it is kept.
#[test]
fn a_server_tool_call_in_the_stream_is_not_run_here() {
    let frames = [
        tool_delta(json!({"index": 0, "id": "s", "function": {
            "name": "openrouter:web_search", "arguments": "{\"query\":\"rust\"}"}})),
        tool_delta(json!({"index": 1, "id": "f", "function": {
            "name": "fetch_page", "arguments": "{}"}})),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
    ];
    let turn = decode(&frames)
        .unwrap()
        .into_turn("m", std::time::Duration::ZERO);
    let names: Vec<&str> = turn
        .tool_calls
        .iter()
        .map(|call| call.name.as_str())
        .collect();
    assert_eq!(names, ["fetch_page"]);
}
