use serde_json::json;

use super::routing::Routing;
use super::Message;
use crate::AgentConfig;

/// The chat-completions body: system message, committed history, tools, provider block.
/// The provider block allows only the model's strict zero-retention endpoints.
pub(crate) fn chat_body(
    config: &AgentConfig,
    routing: &Routing,
    system: &str,
    history: &[Message],
    tools: &serde_json::Value,
) -> serde_json::Value {
    let mut messages = vec![json!({"role": "system", "content": system})];
    messages.extend(
        history
            .iter()
            .map(|message| serde_json::to_value(message).unwrap_or(serde_json::Value::Null)),
    );
    let provider = json!({
        "zdr": true,
        "data_collection": "deny",
        "require_parameters": true,
        "only": routing.only,
        "ignore": routing.ignore,
    });
    json!({
        "model": config.model,
        "stream": true,
        "messages": messages,
        "tools": tools,
        "provider": provider,
    })
}
