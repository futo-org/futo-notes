//! Debug builds: a local stand-in for OpenRouter, for driving the app without a key.
use futo_notes_agent as agent;

/// The key a stand-in receives instead of the saved one.
pub(crate) const STAND_IN_KEY: &str = "futo-chat-stand-in";

/// Routes to `url` only when it is a stand-in on this machine (loopback http), and then
/// with a made-up key: the saved OpenRouter key goes to OpenRouter and nowhere else.
pub(crate) fn stand_in(config: &mut agent::AgentConfig, url: Option<String>) {
    let Some(url) = url else { return };
    let host = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |(host, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) {
            host
        } else {
            ""
        }
    });
    if matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        config.base_url = url;
        config.api_key = STAND_IN_KEY.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> agent::AgentConfig {
        agent::AgentConfig::new("sk-or-real".into(), "m".into(), "today".into())
    }

    #[test]
    fn a_local_stand_in_gets_a_made_up_key_and_anything_else_is_ignored() {
        let mut local = config();
        stand_in(&mut local, Some("http://127.0.0.1:4100".into()));
        assert_eq!(local.base_url, "http://127.0.0.1:4100");
        assert_eq!(local.api_key, STAND_IN_KEY);

        for url in [
            "https://example.com",
            "http://example.com:80",
            "http://127.0.0.1.example.com",
            "http://localhost@evil.test",
        ] {
            let mut remote = config();
            stand_in(&mut remote, Some(url.into()));
            assert_eq!(remote.base_url, agent::DEFAULT_BASE_URL, "{url}");
            assert_eq!(remote.api_key, "sk-or-real", "{url}");
        }
    }
}
