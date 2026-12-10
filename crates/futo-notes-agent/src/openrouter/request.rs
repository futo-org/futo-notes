use serde_json::json;

use super::Message;
use crate::AgentConfig;

/// The chat-completions body: system message, committed history, tools, provider block.
pub(crate) fn chat_body(
    config: &AgentConfig,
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
    let mut provider = json!({"zdr": true, "data_collection": "deny", "require_parameters": true});
    if !config.provider_only.is_empty() {
        provider["only"] = json!(config.provider_only);
    }
    json!({
        "model": config.model,
        "stream": true,
        "messages": messages,
        "tools": tools,
        "provider": provider,
    })
}
