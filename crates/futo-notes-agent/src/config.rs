pub const DEFAULT_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const CALL_LIMIT: u32 = 50;
/// The SearXNG instance behind web_search. Empty leaves web_search and fetch_page out:
/// the server is not chosen yet.
pub const DEFAULT_SEARXNG_URL: &str = "";

#[derive(Clone, PartialEq)]
pub struct AgentConfig {
    pub api_key: String,
    pub model: String,
    /// None = DEFAULT_SYSTEM_PROMPT. The date/folder context block is always appended.
    pub system_prompt: Option<String>,
    /// Human-readable local date from the shell, e.g. "Thursday, 10 December 2026 (2026-12-10)".
    pub today: String,
    pub base_url: String,
    pub call_limit: u32,
    /// Endpoint slugs for provider.only; empty = field not sent.
    pub provider_only: Vec<String>,
    /// SearXNG base URL for web_search; empty = no web tools.
    pub searxng_url: String,
}

impl AgentConfig {
    pub fn new(api_key: String, model: String, today: String) -> Self {
        Self {
            api_key,
            model,
            system_prompt: None,
            today,
            base_url: DEFAULT_BASE_URL.to_owned(),
            call_limit: CALL_LIMIT,
            provider_only: Vec::new(),
            searxng_url: DEFAULT_SEARXNG_URL.to_owned(),
        }
    }
}

/// The key is never printed.
impl std::fmt::Debug for AgentConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentConfig")
            .field("api_key", &"[key]")
            .field("model", &self.model)
            .field("system_prompt", &self.system_prompt)
            .field("today", &self.today)
            .field("base_url", &self.base_url)
            .field("call_limit", &self.call_limit)
            .field("provider_only", &self.provider_only)
            .field("searxng_url", &self.searxng_url)
            .finish()
    }
}
