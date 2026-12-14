//! web_search: one query to a SearXNG instance's JSON API.
use std::time::Duration;

use reqwest::header::ACCEPT;
use reqwest::Url;
use serde_json::{json, Value};

use super::fetch::{describe, read_capped, MAX_BYTES};
use super::WebOutcome;

const TIMEOUT: Duration = Duration::from_secs(15);
const RESULTS: usize = 10;
const TITLE_CHARS: usize = 200;
const SNIPPET_CHARS: usize = 300;

fn clip(text: &str, cap: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= cap {
        return text;
    }
    let mut out: String = text.chars().take(cap).collect();
    out.push('…');
    out
}

/// GET `{base}/search?q=…&format=json[&pageno=N]`. The base is the app's own setting,
/// not a URL from the conversation, so it is not held to fetch_page's address rule.
pub(crate) async fn search(client: &reqwest::Client, base: &str, args: &Value) -> WebOutcome {
    let Some(query) = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|query| !query.is_empty())
    else {
        return WebOutcome::error("query is required");
    };
    let page = args
        .get("page")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
        })
        .unwrap_or(1)
        .clamp(1, 10);
    let Ok(mut url) = Url::parse(&format!("{}/search", base.trim_end_matches('/'))) else {
        return WebOutcome::error(format!("the search server address {base} is not a URL"));
    };
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("format", "json");
    if page > 1 {
        url.query_pairs_mut()
            .append_pair("pageno", &page.to_string());
    }
    let sent = client
        .get(url)
        .header(ACCEPT, "application/json")
        .timeout(TIMEOUT)
        .send()
        .await;
    let response = match sent {
        Ok(response) => response,
        Err(error) => {
            return WebOutcome::error(format!(
                "could not reach the search server: {}",
                describe(&error)
            ))
        }
    };
    let status = response.status().as_u16();
    if status != 200 {
        let hint = match status {
            403 => ". JSON output is probably not enabled on this SearXNG instance (search.formats in its settings.yml must list json)",
            429 => ". SearXNG is rate limiting; its limiter may be on",
            _ => "",
        };
        return WebOutcome::error(format!("the search server answered HTTP {status}{hint}"));
    }
    let body = match read_capped(response, MAX_BYTES).await {
        Ok((body, _)) => body,
        Err(error) => return WebOutcome::error(format!("could not read search results: {error}")),
    };
    let Ok(answer) = serde_json::from_slice::<Value>(&body) else {
        return WebOutcome::error("the search server did not answer with JSON");
    };
    parse(query, page, &answer)
}

fn parse(query: &str, page: u64, answer: &Value) -> WebOutcome {
    let mut results = Vec::new();
    let mut urls = Vec::new();
    for item in answer
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(url) = item
            .get("url")
            .and_then(Value::as_str)
            .and_then(super::normalize)
        else {
            continue;
        };
        if urls.contains(&url) {
            continue;
        }
        let text =
            |key: &str, cap: usize| clip(item.get(key).and_then(Value::as_str).unwrap_or(""), cap);
        let mut engines: Vec<&str> = item
            .get("engines")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if engines.is_empty() {
            engines.extend(item.get("engine").and_then(Value::as_str));
        }
        results.push(json!({
            "title": text("title", TITLE_CHARS),
            "url": url,
            "snippet": text("content", SNIPPET_CHARS),
            "engines": engines,
        }));
        urls.push(url);
        if results.len() == RESULTS {
            break;
        }
    }
    let mut result = json!({ "query": query, "page": page, "results": results });
    if urls.is_empty() {
        result["note"] = json!("No results. Try other or fewer words.");
        // [[engine, reason], …]: say why when every engine failed.
        let failed: Vec<String> = answer
            .get("unresponsive_engines")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .map(|pair| {
                let part = |at: usize| pair.get(at).and_then(Value::as_str).unwrap_or("");
                format!("{} ({})", part(0), part(1))
            })
            .collect();
        if !failed.is_empty() {
            result["unresponsive_engines"] = json!(failed);
        }
    } else {
        result["more"] = json!(format!("Call again with page {} for more.", page + 1));
    }
    WebOutcome {
        result: result.to_string(),
        urls,
    }
}
