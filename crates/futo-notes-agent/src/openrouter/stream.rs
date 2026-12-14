//! SSE line framing, chunk decoding, tool-call assembly, reasoning merge, citations, usage, and
//! HTTP/stream error classification.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::watch::Receiver;

use super::{ModelTurn, StreamDelta, ToolCall, TurnError};
use crate::{Failure, FailureKind, Usage};

const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const ERROR_BODY_LIMIT: usize = 64 * 1024;

pub(crate) fn failure(
    kind: FailureKind,
    status: Option<u16>,
    detail: impl Into<String>,
) -> Failure {
    Failure {
        kind,
        status,
        detail: detail.into(),
    }
}

/// A reqwest error with its source chain, since the top-level text alone hides the cause.
pub(crate) fn network_failure(error: &reqwest::Error) -> Failure {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    failure(FailureKind::Network, None, text)
}

/// `error_type` first, then the status.
pub(crate) fn classify(status: Option<u16>, error_type: Option<&str>) -> FailureKind {
    match error_type {
        Some("context_length_exceeded" | "max_tokens_exceeded" | "token_limit_exceeded") => {
            return FailureKind::ContextFull
        }
        Some("rate_limit_exceeded") => return FailureKind::RateLimited,
        Some("payment_required") => return FailureKind::Credits,
        Some("authentication") => return FailureKind::Auth,
        Some("provider_overloaded" | "provider_unavailable" | "timeout" | "server") => {
            return FailureKind::Provider
        }
        Some("permission_denied" | "content_policy_violation" | "refusal") => {
            return FailureKind::Other
        }
        _ => {}
    }
    match status {
        Some(401) => FailureKind::Auth,
        Some(402) => FailureKind::Credits,
        Some(404 | 503) => FailureKind::RoutingRefused,
        Some(408 | 500 | 502 | 504) => FailureKind::Provider,
        Some(429) => FailureKind::RateLimited,
        _ => FailureKind::Other,
    }
}

fn error_type(error: &Value) -> Option<&str> {
    error
        .pointer("/metadata/error_type")
        .and_then(Value::as_str)
}

/// A non-2xx response: `HTTP <status>: <raw body>`.
pub(crate) fn http_failure(status: u16, body: &str) -> Failure {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let kind = classify(
        Some(status),
        parsed
            .as_ref()
            .and_then(|value| value.get("error"))
            .and_then(error_type),
    );
    failure(kind, Some(status), format!("HTTP {status}: {body}"))
}

/// An in-stream `error`: `code` is a number or a string ("429", or a word such as
/// "rate_limit_exceeded" when `metadata.error_type` is absent).
fn chunk_error_failure(error: &Value, raw: &str) -> Failure {
    let code = error.get("code");
    let status = code
        .and_then(|code| {
            code.as_u64()
                .or_else(|| code.as_str().and_then(|text| text.trim().parse().ok()))
        })
        .and_then(|code| u16::try_from(code).ok());
    let kind_word = error_type(error).or_else(|| {
        code.and_then(Value::as_str)
            .filter(|text| text.parse::<u64>().is_err())
    });
    failure(classify(status, kind_word), status, raw)
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct Decoder {
    buf: Vec<u8>,
    data: Vec<String>,
    done: bool,
    content: String,
    reasoning: String,
    detail_reasoning: String,
    details: Vec<Value>,
    calls: BTreeMap<u64, PartialCall>,
    cited_urls: Vec<String>,
    finish_reason: Option<String>,
    model: Option<String>,
    usage: Option<Value>,
}

impl Decoder {
    fn push(
        &mut self,
        bytes: &[u8],
        on_delta: &mut (dyn FnMut(StreamDelta) + Send),
    ) -> Result<(), Failure> {
        self.buf.extend_from_slice(bytes);
        while let Some(end) = self.buf.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            self.line(&line[..line.len() - 1], on_delta)?;
            if self.done {
                break;
            }
        }
        Ok(())
    }

    /// Byte stream over: a final unterminated line and event still count.
    fn finish_input(
        &mut self,
        on_delta: &mut (dyn FnMut(StreamDelta) + Send),
    ) -> Result<(), Failure> {
        if !self.done {
            let rest = std::mem::take(&mut self.buf);
            if !rest.is_empty() {
                self.line(&rest, on_delta)?;
            }
            self.dispatch(on_delta)?;
        }
        Ok(())
    }

    fn line(
        &mut self,
        raw: &[u8],
        on_delta: &mut (dyn FnMut(StreamDelta) + Send),
    ) -> Result<(), Failure> {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let line = std::str::from_utf8(raw).map_err(|error| {
            failure(
                FailureKind::Protocol,
                None,
                format!("stream line is not UTF-8: {error}"),
            )
        })?;
        if line.is_empty() {
            return self.dispatch(on_delta);
        }
        if line.starts_with(':') {
            return Ok(());
        }
        if let Some(value) = line.strip_prefix("data:") {
            self.data
                .push(value.strip_prefix(' ').unwrap_or(value).to_owned());
        }
        Ok(())
    }

    fn dispatch(&mut self, on_delta: &mut (dyn FnMut(StreamDelta) + Send)) -> Result<(), Failure> {
        if self.data.is_empty() {
            return Ok(());
        }
        let data = std::mem::take(&mut self.data).join("\n");
        if data.trim() == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let chunk: Value = serde_json::from_str(&data)
            .map_err(|_| failure(FailureKind::Protocol, None, data.clone()))?;
        if let Some(error) = chunk.get("error").filter(|error| !error.is_null()) {
            return Err(chunk_error_failure(error, &data));
        }
        self.chunk(&chunk, on_delta)
            .map_err(|detail| failure(FailureKind::Protocol, None, format!("{detail}: {data}")))
    }

    fn chunk(
        &mut self,
        chunk: &Value,
        on_delta: &mut (dyn FnMut(StreamDelta) + Send),
    ) -> Result<(), String> {
        if self.model.is_none() {
            self.model = chunk
                .get("model")
                .and_then(Value::as_str)
                .filter(|model| !model.is_empty())
                .map(str::to_owned);
        }
        if let Some(usage) = chunk.get("usage").filter(|usage| usage.is_object()) {
            self.usage = Some(usage.clone());
        }
        let Some(choice) = chunk.pointer("/choices/0") else {
            return Ok(());
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = Some(reason.to_owned());
        }
        if let Some(annotations) = choice
            .pointer("/delta/annotations")
            .and_then(Value::as_array)
        {
            self.cite(annotations);
        }
        let Some(delta) = choice.get("delta") else {
            return Ok(());
        };
        if let Some(text) = non_empty(delta.get("content")) {
            self.content.push_str(text);
            on_delta(StreamDelta::Text(text.to_owned()));
        }
        if let Some(text) = non_empty(delta.get("reasoning")) {
            self.reasoning.push_str(text);
            on_delta(StreamDelta::Reasoning(text.to_owned()));
        }
        if let Some(details) = delta.get("reasoning_details").and_then(Value::as_array) {
            for detail in details {
                self.merge_detail(detail, on_delta);
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                self.merge_call(call)?;
            }
        }
        Ok(())
    }

    /// `url_citation` annotations, as Chat Completions nests them (`url_citation.url`) or
    /// flat (`url`). Anything else, or a URL that is not http(s), is ignored.
    fn cite(&mut self, annotations: &[Value]) {
        for annotation in annotations {
            if annotation.get("type").and_then(Value::as_str) != Some("url_citation") {
                continue;
            }
            let url = annotation
                .pointer("/url_citation/url")
                .or_else(|| annotation.get("url"))
                .and_then(Value::as_str)
                .and_then(crate::web::normalize);
            if let Some(url) = url.filter(|url| !self.cited_urls.contains(url)) {
                self.cited_urls.push(url);
            }
        }
    }

    fn merge_detail(&mut self, detail: &Value, on_delta: &mut (dyn FnMut(StreamDelta) + Send)) {
        let Some(fields) = detail.as_object() else {
            return;
        };
        // Display text comes from `reasoning` when the stream has it, else from the details.
        for key in ["text", "summary"] {
            if let Some(text) = non_empty(fields.get(key)) {
                self.detail_reasoning.push_str(text);
                if self.reasoning.is_empty() {
                    on_delta(StreamDelta::Reasoning(text.to_owned()));
                }
            }
        }
        let index = fields.get("index").and_then(Value::as_u64).unwrap_or(0);
        let kind = fields.get("type").and_then(Value::as_str);
        let existing = self.details.iter_mut().find(|held| {
            held.get("index").and_then(Value::as_u64).unwrap_or(0) == index
                && (kind.is_none() || held.get("type").and_then(Value::as_str) == kind)
        });
        let Some(Value::Object(held)) = existing else {
            self.details.push(detail.clone());
            return;
        };
        for (key, value) in fields {
            if value.is_null() {
                continue;
            }
            match (held.get_mut(key), value) {
                (Some(Value::String(old)), Value::String(new))
                    if matches!(key.as_str(), "text" | "summary" | "data") =>
                {
                    old.push_str(new);
                }
                _ => {
                    held.insert(key.clone(), value.clone());
                }
            }
        }
    }

    /// One tool-call fragment, joined to the call its `index` names. A fragment naming a
    /// different id or function than its call already has would mix two calls' arguments:
    /// the stream is refused instead.
    fn merge_call(&mut self, call: &Value) -> Result<(), String> {
        let index = match call.get("index").and_then(Value::as_u64) {
            Some(index) => index,
            None => self.unindexed(non_empty(call.get("id")))?,
        };
        let held = self.calls.entry(index).or_default();
        let function = call.get("function");
        let name = non_empty(function.and_then(|function| function.get("name")));
        for (field, given, held) in [
            ("id", non_empty(call.get("id")), &mut held.id),
            ("name", name, &mut held.name),
        ] {
            match given {
                Some(given) if held.is_empty() => given.clone_into(held),
                Some(given) if given != held => {
                    return Err(format!(
                        "tool call {index} has two {field}s, {held} and {given}"
                    ))
                }
                _ => {}
            }
        }
        if let Some(fragment) = function
            .and_then(|function| function.get("arguments"))
            .and_then(Value::as_str)
        {
            held.arguments.push_str(fragment);
        }
        Ok(())
    }

    /// The call a fragment without an index belongs to (some providers omit it): the call
    /// with its id, else a new call when it brings an id, else the one open call. With two
    /// open and no id it could be either: refused.
    fn unindexed(&self, id: Option<&str>) -> Result<u64, String> {
        let next = self.calls.keys().next_back().map_or(0, |last| last + 1);
        if let Some(id) = id {
            let known = self.calls.iter().find(|(_, held)| held.id == id);
            return Ok(known.map_or(next, |(index, _)| *index));
        }
        match self.calls.len() {
            0 => Ok(0),
            1 => Ok(next - 1),
            _ => Err("a tool call fragment has no index".to_owned()),
        }
    }

    fn into_turn(self, requested_model: &str, elapsed: Duration) -> ModelTurn {
        let usage = self.usage.unwrap_or(Value::Null);
        let count = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64).unwrap_or(0);
        let reasoning = if self.reasoning.is_empty() {
            self.detail_reasoning
        } else {
            self.reasoning
        };
        // Ids must be unique: a result is matched to its call by id.
        let mut ids: Vec<String> = Vec::new();
        // A server tool (`openrouter:…`) already ran on OpenRouter's side: never run here.
        let tool_calls = self
            .calls
            .into_iter()
            .filter(|(_, call)| !call.name.starts_with("openrouter:"))
            .map(|(index, call)| ToolCall {
                id: {
                    let mut id = call.id;
                    if id.is_empty() || ids.contains(&id) {
                        id = format!("call_{index}");
                    }
                    while ids.contains(&id) {
                        id.push('_');
                    }
                    ids.push(id.clone());
                    id
                },
                name: call.name,
                arguments: if call.arguments.trim().is_empty() {
                    "{}".to_owned()
                } else {
                    call.arguments
                },
            })
            .collect();
        ModelTurn {
            content: self.content,
            reasoning,
            reasoning_details: self.details,
            tool_calls,
            cited_urls: self.cited_urls,
            usage: Usage {
                model: self.model.unwrap_or_else(|| requested_model.to_owned()),
                prompt_tokens: count("/prompt_tokens"),
                completion_tokens: count("/completion_tokens"),
                reasoning_tokens: count("/completion_tokens_details/reasoning_tokens"),
                cost: usage.get("cost").and_then(Value::as_f64),
                elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                finish_reason: self.finish_reason,
            },
        }
    }
}

fn non_empty(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn idle() -> TurnError {
    TurnError::Failed(failure(FailureKind::Network, None, "no data for 120 s"))
}

/// Resolves when the run is cancelled. A dropped sender never cancels.
async fn cancelled(cancel: &mut Receiver<bool>) {
    loop {
        let stopped = *cancel.borrow_and_update();
        if stopped {
            return;
        }
        if cancel.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub(crate) async fn run(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    body: Value,
    cancel: &mut Receiver<bool>,
    on_delta: &mut (dyn FnMut(StreamDelta) + Send),
) -> Result<ModelTurn, TurnError> {
    let started = Instant::now();
    let requested_model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let bytes = serde_json::to_vec(&body)
        .map_err(|error| TurnError::Failed(failure(FailureKind::Other, None, error.to_string())))?;
    let request = client
        .post(format!(
            "{}/chat/completions",
            base_url.trim_end_matches('/')
        ))
        .bearer_auth(api_key)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .body(bytes);
    // The idle deadline covers the wait for the headers and for an error body too, so a
    // server that accepts the connection and never answers cannot hold the run open.
    let mut response = tokio::select! {
        biased;
        () = cancelled(cancel) => return Err(TurnError::Cancelled),
        sent = tokio::time::timeout(IDLE_TIMEOUT, request.send()) => match sent {
            Err(_) => return Err(idle()),
            Ok(sent) => sent.map_err(|error| TurnError::Failed(network_failure(&error)))?,
        },
    };
    let status = response.status();
    if !status.is_success() {
        let mut raw = Vec::new();
        while raw.len() < ERROR_BODY_LIMIT {
            let next = tokio::select! {
                biased;
                () = cancelled(cancel) => return Err(TurnError::Cancelled),
                next = tokio::time::timeout(IDLE_TIMEOUT, response.chunk()) => next,
            };
            match next {
                Ok(Ok(Some(piece))) => raw.extend_from_slice(&piece),
                Ok(Ok(None) | Err(_)) | Err(_) => break,
            }
        }
        raw.truncate(ERROR_BODY_LIMIT);
        let text = String::from_utf8_lossy(&raw);
        return Err(TurnError::Failed(http_failure(status.as_u16(), &text)));
    }

    let mut decoder = Decoder::default();
    loop {
        let next = tokio::select! {
            biased;
            () = cancelled(cancel) => return Err(TurnError::Cancelled),
            next = tokio::time::timeout(IDLE_TIMEOUT, response.chunk()) => next,
        };
        match next {
            Err(_) => return Err(idle()),
            Ok(Err(error)) => return Err(TurnError::Failed(network_failure(&error))),
            Ok(Ok(Some(piece))) => {
                decoder.push(&piece, on_delta).map_err(TurnError::Failed)?;
                if decoder.done {
                    break;
                }
            }
            Ok(Ok(None)) => break,
        }
    }
    decoder.finish_input(on_delta).map_err(TurnError::Failed)?;
    decoder.check_end().map_err(TurnError::Failed)?;
    Ok(decoder.into_turn(&requested_model, started.elapsed()))
}

impl Decoder {
    /// A stream that stopped short, or that the provider ended with `finish_reason:
    /// "error"` (with or without an error object), is a failure: neither its text nor its
    /// tool calls are kept.
    fn check_end(&self) -> Result<(), Failure> {
        if self.finish_reason.as_deref() == Some("error") {
            return Err(failure(
                FailureKind::Provider,
                None,
                "the provider ended the reply with finish_reason \"error\"",
            ));
        }
        if !self.done && self.finish_reason.is_none() {
            return Err(failure(
                FailureKind::Network,
                None,
                "stream ended before it finished",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
