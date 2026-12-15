use serde::{Deserialize, Serialize};

use crate::{Failure, FailureKind};

pub mod models;
pub(crate) mod request;
pub(crate) mod routing;
pub(crate) mod stream;

/// reqwest client: tls_backend_preconfigured(futo_notes_sync::bundled_roots_client_config()),
/// connect_timeout 10 s, NO total timeout, redirect Policy::none().
pub fn http_client() -> Result<reqwest::Client, Failure> {
    let other = |detail: String| Failure {
        kind: FailureKind::Other,
        status: None,
        detail,
    };
    let tls =
        futo_notes_sync::bundled_roots_client_config().map_err(|error| other(error.to_string()))?;
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| other(error.to_string()))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    User {
        content: String,
    },
    Assistant {
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reasoning_details: Vec<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<WireToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: WireFunction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireFunction {
    pub name: String,
    pub arguments: String,
}

pub(crate) enum StreamDelta {
    Text(String),
    Reasoning(String),
}

pub(crate) struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

pub(crate) struct ModelTurn {
    pub content: String,
    pub reasoning: String,
    pub reasoning_details: Vec<serde_json::Value>,
    pub tool_calls: Vec<ToolCall>,
    /// The `url_citation` URLs of the reply (web search results), normalized.
    pub cited_urls: Vec<String>,
    /// Elapsed and model filled in.
    pub usage: crate::Usage,
}

pub(crate) enum TurnError {
    Cancelled,
    Failed(Failure),
}

pub(crate) async fn stream_turn(
    client: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    body: serde_json::Value,
    cancel: &mut tokio::sync::watch::Receiver<bool>,
    on_delta: &mut (dyn FnMut(StreamDelta) + Send),
) -> Result<ModelTurn, TurnError> {
    // A gateway may echo the request: the key never reaches a saved failure.
    let result = stream::run(client, base_url, api_key, body, cancel, on_delta).await;
    result.map_err(|error| match error {
        TurnError::Failed(mut failure) if !api_key.is_empty() => {
            failure.detail = failure.detail.replace(api_key, "[key]");
            TurnError::Failed(failure)
        }
        other => other,
    })
}
