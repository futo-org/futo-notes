//! fetch_page, and the rule that keeps it to URLs this conversation has already seen.
//! Web search itself is OpenRouter's server tool (`tools::WEB_SEARCH_TOOL`); its results
//! reach the core only as the reply's `url_citation` annotations.
//!
//! A page or a search result can tell the model to put the user's notes into a URL and
//! fetch it. fetch_page therefore takes only a URL that appeared in a user message, in
//! the part of a note read_note delivered, in a web search citation or as a link on a
//! page already fetched; the conversation keeps that list (`Conversation::seen_urls`).
use std::collections::{BTreeSet, HashSet};

use reqwest::Url;

mod address;
mod fetch;
mod html;

pub(crate) use address::is_public;
pub(crate) use fetch::{fetch_client, fetch_page, FetchRequest};

/// What fetch_page returns: the JSON result, and the URLs it showed the model.
pub(crate) struct WebOutcome {
    pub result: String,
    pub urls: Vec<String>,
}

/// The longest URL an error message quotes.
const ERROR_URL_CHARS: usize = 200;

impl WebOutcome {
    /// An error result, its message cut so the result fits `RESULT_CAP` like any other.
    pub(crate) fn error(message: impl Into<String>) -> Self {
        let message = message.into();
        let (result, _) = fit(fetch::RESULT_CAP, fetch::RESULT_CAP, |take| {
            serde_json::json!({ "error": clip(&message, take) }).to_string()
        });
        Self {
            result,
            urls: Vec::new(),
        }
    }
}

/// `url` short enough to quote in an error message.
fn quote_url(url: &str) -> String {
    clip(url, ERROR_URL_CHARS)
}

/// Ports fetch_page connects to, besides the scheme's default.
const PORTS: [u16; 3] = [80, 443, 8080];

/// False outside tests; unit tests on mock servers (random ports) allow any port.
#[cfg(not(test))]
fn any_port() -> bool {
    false
}

#[cfg(test)]
use tests::any_port;

/// The form a URL is compared in: parsed, http or https with a host, no fragment. None
/// for a URL fetch_page would refuse whatever its address (`refusal`), so such a URL
/// never joins the seen-URL list.
pub(crate) fn normalize(text: &str) -> Option<String> {
    let mut url = Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    if refusal(&url).is_some() {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

/// Why fetch_page will not open `url` wherever it points: it carries a user name or
/// password, or names a port other than 80, 443 and 8080.
fn refusal(url: &Url) -> Option<String> {
    credentials_refusal(url).or_else(|| port_refusal(url))
}

fn credentials_refusal(url: &Url) -> Option<String> {
    (!url.username().is_empty() || url.password().is_some())
        .then(|| "the URL has a user name or password; fetch_page does not open those".to_owned())
}

fn port_refusal(url: &Url) -> Option<String> {
    let port = url.port()?;
    if PORTS.contains(&port) || any_port() {
        return None;
    }
    Some(format!(
        "{} uses port {port}; fetch_page opens only ports 80, 443 and 8080",
        quote_url(url.as_str())
    ))
}

/// Every http(s) URL written in `text`, normalized and without repeats, in the order
/// written: as written, and without trailing punctuation or a closing bracket the URL did
/// not open. Lazy and linear in `text`, so `take(n)` stops the scan at the nth URL.
pub(crate) fn urls_in(text: &str) -> impl Iterator<Item = String> + '_ {
    // ASCII lowercasing keeps every byte offset, so offsets in `lower` index `text`.
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    let mut seen = HashSet::new();
    let mut queued: Vec<String> = Vec::with_capacity(2);
    std::iter::from_fn(move || loop {
        if let Some(url) = queued.pop() {
            return Some(url);
        }
        let at = from + lower[from..].find("http")?;
        let rest = &lower[at..];
        if !(rest.starts_with("https://") || rest.starts_with("http://")) {
            from = at + "http".len();
            continue;
        }
        let candidate = &text[at..];
        let end = candidate
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`'))
            .unwrap_or(candidate.len());
        from = at + end;
        let raw = &candidate[..end];
        // Popped last-in first: the trimmed form comes out before the raw one.
        for url in [raw, trim_url(raw)].into_iter().filter_map(normalize) {
            if seen.insert(url.clone()) {
                queued.push(url);
            }
        }
    })
}

/// `url` without trailing punctuation or closing brackets it did not open. Counts the
/// brackets once, so a long run of them stays linear.
fn trim_url(url: &str) -> &str {
    let count = |c: char| url.matches(c).count();
    let open = [count('('), count('['), count('{')];
    let mut close = [count(')'), count(']'), count('}')];
    let mut end = url.len();
    for last in url.chars().rev() {
        let bracket = [')', ']', '}'].iter().position(|&c| c == last);
        match bracket {
            Some(kind) if open[kind] < close[kind] => close[kind] -= 1,
            None if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') => {}
            _ => break,
        }
        end -= last.len_utf8();
    }
    &url[..end]
}

/// The fetch_page arguments, checked against the URLs this conversation has seen.
pub(crate) fn fetch_request(
    args: &serde_json::Value,
    seen: &BTreeSet<String>,
) -> Result<FetchRequest, String> {
    let Some(asked) = args.get("url").and_then(serde_json::Value::as_str) else {
        return Err("url is required".to_owned());
    };
    if let Some(reason) = Url::parse(asked.trim()).ok().and_then(|url| refusal(&url)) {
        return Err(reason);
    }
    let Some(url) = normalize(asked) else {
        return Err(format!("{} is not an http or https URL", quote_url(asked)));
    };
    if !seen.contains(&url) {
        let asked = quote_url(asked);
        return Err(format!(
            "{asked} has not appeared in this conversation. fetch_page only opens a URL exactly as it appeared in a user message, a note you read, a web search result or a link on a page already fetched. Do not build or change URLs; search for the page instead."
        ));
    }
    let offset = args
        .get("offset")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
        })
        .unwrap_or(0) as usize;
    let url = Url::parse(&url).map_err(|error| error.to_string())?;
    Ok(FetchRequest { url, offset })
}

/// Shrinks `take` until the JSON `build` makes fits in `cap` characters, and returns it
/// with the take used. When even an empty take does not fit, an error that does (take 0):
/// the result never exceeds `cap`.
fn fit(cap: usize, mut take: usize, build: impl Fn(usize) -> String) -> (String, usize) {
    loop {
        let result = build(take);
        if result.chars().count() <= cap {
            return (result, take);
        }
        if take == 0 {
            let error = serde_json::json!({ "error": "the result is too long to return" });
            return (error.to_string(), 0);
        }
        take = take * 4 / 5;
    }
}

/// `text` cut to at most `max` characters, the last of them an ellipsis when it was cut.
fn clip(text: &str, max: usize) -> String {
    if text.char_indices().nth(max).is_none() {
        return text.to_owned();
    }
    match max.checked_sub(1) {
        Some(keep) => {
            let at = text
                .char_indices()
                .nth(keep)
                .map_or(text.len(), |(at, _)| at);
            format!("{}…", &text[..at])
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
