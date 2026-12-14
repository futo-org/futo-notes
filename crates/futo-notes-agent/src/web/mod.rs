//! fetch_page, and the rule that keeps it to URLs this conversation has already seen.
//! Web search itself is OpenRouter's server tool (`tools::WEB_SEARCH_TOOL`); its results
//! reach the core only as the reply's `url_citation` annotations.
//!
//! A page or a search result can tell the model to put the user's notes into a URL and
//! fetch it. fetch_page therefore takes only a URL that appeared in a user message, in
//! the part of a note read_note delivered, in a web search citation or as a link on a
//! page already fetched; the conversation keeps that list (`Conversation::seen_urls`).
use std::collections::BTreeSet;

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

impl WebOutcome {
    pub(crate) fn error(message: impl Into<String>) -> Self {
        Self {
            result: serde_json::json!({ "error": message.into() }).to_string(),
            urls: Vec::new(),
        }
    }
}

/// The form a URL is compared in: parsed, http or https with a host, no fragment.
pub(crate) fn normalize(text: &str) -> Option<String> {
    let mut url = Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

/// Every http(s) URL written in `text`, normalized: as written, and without trailing
/// punctuation or a closing bracket the URL did not open.
pub(crate) fn urls_in(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find_scheme(&lower[from..]).map(|at| from + at) {
        let candidate = &text[at..];
        let end = candidate
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`'))
            .unwrap_or(candidate.len());
        let raw = &candidate[..end];
        for url in [trim_url(raw), raw].into_iter().filter_map(normalize) {
            if !found.contains(&url) {
                found.push(url);
            }
        }
        from = at + end.max(1);
    }
    found
}

fn find_scheme(lower: &str) -> Option<usize> {
    [lower.find("https://"), lower.find("http://")]
        .into_iter()
        .flatten()
        .min()
}

fn trim_url(mut url: &str) -> &str {
    loop {
        let Some(last) = url.chars().last() else {
            return url;
        };
        let unbalanced = |open: char, close: char| {
            last == close && url.matches(open).count() < url.matches(close).count()
        };
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?')
            || unbalanced('(', ')')
            || unbalanced('[', ']')
            || unbalanced('{', '}')
        {
            url = &url[..url.len() - last.len_utf8()];
        } else {
            return url;
        }
    }
}

/// The fetch_page arguments, checked against the URLs this conversation has seen.
pub(crate) fn fetch_request(
    args: &serde_json::Value,
    seen: &BTreeSet<String>,
) -> Result<FetchRequest, String> {
    let Some(asked) = args.get("url").and_then(serde_json::Value::as_str) else {
        return Err("url is required".to_owned());
    };
    let Some(url) = normalize(asked) else {
        return Err(format!("{asked} is not an http or https URL"));
    };
    if !seen.contains(&url) {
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

/// Shrinks `take` until the JSON `build` makes fits in `cap` characters.
fn fit(cap: usize, mut take: usize, build: impl Fn(usize) -> String) -> String {
    loop {
        let result = build(take);
        if take <= 1 || result.chars().count() <= cap {
            return result;
        }
        take = take * 4 / 5;
    }
}

#[cfg(test)]
mod tests;
