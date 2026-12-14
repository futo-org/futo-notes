use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

use serde_json::{json, Value};

use super::*;

#[path = "../../tests/common/http.rs"]
mod http;
use http::{web_server, Reply};

/// The mock server is on 127.0.0.1; every other address follows the real rule.
fn mock_or_public(ip: IpAddr) -> bool {
    ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || is_public(ip)
}

fn parsed(outcome: &WebOutcome) -> Value {
    serde_json::from_str(&outcome.result).unwrap()
}

fn error_of(outcome: &WebOutcome) -> String {
    parsed(outcome)["error"].as_str().unwrap_or("").to_owned()
}

async fn fetch(url: &str, offset: usize, allow: fetch::Allow) -> WebOutcome {
    let client = fetch_client(allow).unwrap();
    let request = FetchRequest {
        url: Url::parse(url).unwrap(),
        offset,
    };
    fetch_page(&client, request, allow).await
}

#[test]
fn urls_in_finds_urls_and_drops_trailing_punctuation() {
    let text = "See https://example.com/a. Also (HTTP://Example.com/b) and \
                [x](https://en.wikipedia.org/wiki/Rust_(language)), not ftp://x.org or https://";
    assert_eq!(
        urls_in(text),
        vec![
            "https://example.com/a",
            "https://example.com/a.",
            "http://example.com/b",
            "http://example.com/b)",
            "https://en.wikipedia.org/wiki/Rust_(language)",
            "https://en.wikipedia.org/wiki/Rust_(language)),",
        ]
    );
}

#[test]
fn normalize_drops_the_fragment_and_refuses_other_schemes() {
    assert_eq!(
        normalize("https://Example.com/a#part").as_deref(),
        Some("https://example.com/a")
    );
    assert_eq!(
        normalize("https://example.com").as_deref(),
        Some("https://example.com/")
    );
    assert_eq!(normalize("file:///etc/passwd"), None);
    assert_eq!(normalize("javascript:alert(1)"), None);
    assert_eq!(normalize("not a url"), None);
}

#[test]
fn fetch_request_takes_only_a_seen_url() {
    let seen: BTreeSet<String> = ["https://example.com/a".to_owned()].into();
    let ok = fetch_request(
        &json!({"url": "https://example.com/a#top", "offset": 5}),
        &seen,
    );
    let ok = ok.unwrap();
    assert_eq!((ok.url.as_str(), ok.offset), ("https://example.com/a", 5));

    let unseen = fetch_request(&json!({"url": "https://example.com/a?notes=secret"}), &seen);
    let message = unseen.err().unwrap();
    assert!(
        message.contains("has not appeared in this conversation"),
        "{message}"
    );

    let scheme = fetch_request(&json!({"url": "ftp://example.com/a"}), &seen);
    assert_eq!(
        scheme.err().unwrap(),
        "ftp://example.com/a is not an http or https URL"
    );
    assert_eq!(
        fetch_request(&json!({}), &seen).err().unwrap(),
        "url is required"
    );
}

#[test]
fn is_public_refuses_local_and_special_addresses() {
    for refused in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.101.132.29",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "198.18.0.1",
        "::1",
        "::",
        "fe80::1",
        "fd00::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::a00:1",
        "2002:c0a8:101::1",
    ] {
        assert!(
            !is_public(refused.parse().unwrap()),
            "{refused} counted as public"
        );
    }
    for public in [
        "93.184.215.14",
        "1.1.1.1",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
    ] {
        assert!(is_public(public.parse().unwrap()), "{public} refused");
    }
}

fn searx_result(n: usize) -> Value {
    json!({
        "url": format!("https://site{n}.example/page"),
        "title": format!("  Result\n {n} "),
        "content": "x".repeat(400),
        "engine": "duckduckgo",
        "engines": ["duckduckgo", "brave"],
    })
}

#[tokio::test]
async fn search_returns_compact_capped_results() {
    let mut results: Vec<Value> = (1..=12).map(searx_result).collect();
    results.insert(1, json!({"url": "javascript:alert(1)", "title": "bad"}));
    results.insert(2, searx_result(1));
    let body = json!({"query": "rust", "results": results}).to_string();
    let server = web_server(move |_| Reply::new(200, "application/json", body.clone())).await;
    let client = crate::openrouter::http_client().unwrap();
    let base = format!("{}/", server.base_url);
    let outcome = search(&client, &base, &json!({"query": "rust lang", "page": 2})).await;

    assert_eq!(
        server.paths(),
        vec!["/search?q=rust+lang&format=json&pageno=2"]
    );
    let result = parsed(&outcome);
    let list = result["results"].as_array().unwrap();
    assert_eq!(list.len(), 10);
    assert_eq!(
        list[0],
        json!({
            "title": "Result 1",
            "url": "https://site1.example/page",
            "snippet": format!("{}…", "x".repeat(300)),
            "engines": ["duckduckgo", "brave"],
        })
    );
    assert_eq!(list[1]["url"], "https://site2.example/page");
    assert_eq!(result["page"], 2);
    assert_eq!(outcome.urls.len(), 10);
    assert_eq!(outcome.urls[9], "https://site10.example/page");
}

#[tokio::test]
async fn search_explains_a_403_and_no_results() {
    let server = web_server(|target: &str| {
        if target.contains("q=forbidden") {
            Reply::new(403, "text/html", "Forbidden")
        } else {
            let body = json!({"results": [], "unresponsive_engines": [["google", "timeout"]]});
            Reply::new(200, "application/json", body.to_string())
        }
    })
    .await;
    let client = crate::openrouter::http_client().unwrap();
    let refused = search(&client, &server.base_url, &json!({"query": "forbidden"})).await;
    assert!(
        error_of(&refused).starts_with(
            "the search server answered HTTP 403. JSON output is probably not enabled"
        ),
        "{}",
        refused.result
    );
    let empty = search(&client, &server.base_url, &json!({"query": "nothing"})).await;
    let result = parsed(&empty);
    assert_eq!(result["results"], json!([]));
    assert_eq!(result["unresponsive_engines"], json!(["google (timeout)"]));
    assert!(empty.urls.is_empty());
    let missing = search(&client, &server.base_url, &json!({"query": "  "})).await;
    assert_eq!(error_of(&missing), "query is required");
}

const PAGE: &str = r##"<!doctype html><html><head><title> The  Page </title>
<style>body{color:red}</style><script>steal()</script></head>
<body><nav><a href="/menu">Menu</a></nav>
<div role="navigation"><a href="/side">Side</a></div><ul><li><a hreflang="de" href="/de">Deutsch</a></li></ul>
<h1>Heading</h1><p>Read <a href="/docs/intro#x">the intro</a> or
<a href="https://other.example/b">elsewhere</a>.</p><p><a href="mailto:a@b.c">mail</a>
<a href="#top">top</a></p><div hidden>secret</div><table><tr><th>A</th><th>Longer</th></tr>
<tr><td>1</td><td>2</td></tr></table>
<img src="/pic.png" alt="pic"><footer>Footer text</footer></body></html>"##;

#[tokio::test]
async fn fetch_converts_html_with_absolute_links() {
    let server = web_server(|_| Reply::new(200, "text/html; charset=utf-8", PAGE)).await;
    let url = format!("{}/articles/one", server.base_url);
    let outcome = fetch(&url, 0, mock_or_public).await;
    let result = parsed(&outcome);
    let base = &server.base_url;
    assert_eq!(result["title"], "The Page");
    assert_eq!(
        result["text"],
        format!(
            "# Heading\n\nRead [the intro]({base}/docs/intro) or [elsewhere](https://other.example/b).\n\nmail top\n\n| A | Longer |\n| - | - |\n| 1 | 2 |"
        )
    );
    assert_eq!(result["next_offset"], Value::Null);
    assert_eq!(
        outcome.urls,
        vec![
            format!("{base}/docs/intro"),
            "https://other.example/b".to_owned()
        ]
    );
}

#[tokio::test]
async fn fetch_passes_plain_text_through_and_refuses_binary() {
    let server = web_server(|target: &str| match target {
        "/notes.txt" => Reply::new(200, "text/plain", "line one\nsee https://example.com/x.\n"),
        "/pic.png" => Reply::new(200, "image/png", vec![0x89, b'P', b'N', b'G']),
        _ => Reply::new(404, "text/plain", "missing"),
    })
    .await;
    let base = &server.base_url;
    let text = fetch(&format!("{base}/notes.txt"), 0, mock_or_public).await;
    assert_eq!(
        parsed(&text)["text"],
        "line one\nsee https://example.com/x."
    );
    assert!(text.urls.contains(&"https://example.com/x".to_owned()));

    let image = fetch(&format!("{base}/pic.png"), 0, mock_or_public).await;
    assert_eq!(
        error_of(&image),
        format!(
            "could not fetch {base}/pic.png: the page is image/png; fetch_page reads only HTML and text"
        )
    );
    let missing = fetch(&format!("{base}/gone"), 0, mock_or_public).await;
    assert_eq!(
        error_of(&missing),
        format!("could not fetch {base}/gone: the server answered HTTP 404")
    );
}

#[tokio::test]
async fn fetch_stops_at_the_size_limit() {
    let server = web_server(|_| Reply::new(200, "text/plain", "a".repeat(3 * 1024 * 1024))).await;
    let outcome = fetch(&format!("{}/big", server.base_url), 0, mock_or_public).await;
    let result = parsed(&outcome);
    assert_eq!(result["total_chars"], 2 * 1024 * 1024);
    assert_eq!(
        result["truncated"],
        "The page is larger than 2 MB; only the start was read."
    );
}

#[tokio::test]
async fn fetch_pages_long_text_by_offset() {
    let text: String = (0..3000).map(|n| format!("line {n:04}\n")).collect();
    let body = text.clone();
    let server = web_server(move |_| Reply::new(200, "text/plain", body.clone())).await;
    let url = format!("{}/long", server.base_url);
    let first = parsed(&fetch(&url, 0, mock_or_public).await);
    assert_eq!(first["total_chars"], 30_000 - 1);
    assert_eq!(first["offset"], 0);
    assert_eq!(first["next_offset"], 12_000);
    assert_eq!(first["text"].as_str().unwrap().chars().count(), 12_000);
    let last = parsed(&fetch(&url, 24_000, mock_or_public).await);
    assert_eq!(last["next_offset"], Value::Null);
    assert_eq!(last["text"].as_str().unwrap(), &text.trim()[24_000..]);
}

#[tokio::test]
async fn fetch_follows_a_few_redirects_and_checks_every_hop() {
    let server = web_server(|target: &str| match target {
        "/hop" => Reply::redirect("/final"),
        "/final" => Reply::new(200, "text/plain", "arrived"),
        "/to-loopback" => Reply::redirect("http://127.0.0.2/"),
        "/to-metadata" => Reply::redirect("http://169.254.169.254/latest/meta-data/"),
        "/to-ipv6" => Reply::redirect("http://[::1]/"),
        "/to-file" => Reply::redirect("file:///etc/passwd"),
        _ => Reply::redirect("/loop"),
    })
    .await;
    let base = &server.base_url;
    let hop = fetch(&format!("{base}/hop"), 0, mock_or_public).await;
    assert_eq!(parsed(&hop)["text"], "arrived");
    assert_eq!(parsed(&hop)["url"], format!("{base}/final"));
    assert!(hop.urls.contains(&format!("{base}/final")));

    let refused = "is a private or local address";
    for (path, error) in [
        ("/to-loopback", format!("127.0.0.2 {refused} (127.0.0.2)")),
        (
            "/to-metadata",
            format!("169.254.169.254 {refused} (169.254.169.254)"),
        ),
        ("/to-ipv6", format!("[::1] {refused} (::1)")),
        (
            "/to-file",
            "file:///etc/passwd is not http or https".to_owned(),
        ),
        ("/loop", "more than 3 redirects".to_owned()),
    ] {
        let outcome = fetch(&format!("{base}{path}"), 0, mock_or_public).await;
        let message = error_of(&outcome);
        assert!(
            message.starts_with(&format!("could not fetch {base}{path}: {error}")),
            "{message}"
        );
    }
    assert!(!server.paths().contains(&"/latest/meta-data/".to_owned()));
}

#[tokio::test]
async fn fetch_refuses_local_addresses_by_name_and_by_number() {
    let server = web_server(|_| Reply::new(200, "text/plain", "private")).await;
    let port = server.base_url.rsplit(':').next().unwrap().to_owned();
    let literal = fetch(&server.base_url, 0, is_public).await;
    assert_eq!(
        error_of(&literal),
        format!(
            "could not fetch {}/: 127.0.0.1 is a private or local address (127.0.0.1); fetch_page only reaches public addresses",
            server.base_url
        )
    );
    let named = fetch(&format!("http://localhost:{port}/"), 0, is_public).await;
    let error = error_of(&named);
    assert!(
        error.contains("localhost is a private or local address"),
        "{error}"
    );
    assert!(server.paths().is_empty());
}
