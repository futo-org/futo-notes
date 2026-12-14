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
