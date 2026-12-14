use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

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
        urls_in(text).collect::<Vec<_>>(),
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
        "2001:0:a00:1::80ff:fffe", // Teredo
        "2001:1::1",               // IETF protocol assignments, 2001::/23
        "2001:2::1",               // benchmarking
        "2001:20::1",              // ORCHIDv2
        "::ffff:0:7f00:1",         // SIIT
        "::ffff:0:a00:1",
        "64:ff9b:1::a00:1", // local-use NAT64
        "::1:0:0:1",
        "100::1",  // discard-only
        "3fff::1", // documentation
        "5f00::1", // SRv6 SIDs
        "4000::1", // outside global unicast 2000::/3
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
        "2001:4860:4860::8888",
        "2a00:1450::1",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
        "2002:808:808::1",
    ] {
        assert!(is_public(public.parse().unwrap()), "{public} refused");
    }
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

/// A large sitemap and a long run of closing brackets: linear work, not quadratic.
#[test]
fn urls_in_is_linear_on_a_large_sitemap() {
    let sitemap: String = (0..20_000)
        .map(|n| format!("<url><loc>http://example.com/page/{n}</loc></url>\n"))
        .collect();
    let brackets = format!("https://example.com/a{}", ")".repeat(200_000));
    let started = std::time::Instant::now();
    let urls: Vec<String> = urls_in(&sitemap).collect();
    let trimmed: Vec<String> = urls_in(&brackets).collect();
    let elapsed = started.elapsed();
    assert_eq!(urls.len(), 20_000);
    assert_eq!(urls[19_999], "http://example.com/page/19999");
    assert_eq!(trimmed[0], "https://example.com/a");
    assert!(elapsed.as_secs_f64() < 2.0, "took {elapsed:?}");

    let started = std::time::Instant::now();
    let first: Vec<String> = urls_in(&sitemap.repeat(5)).take(300).collect();
    assert_eq!(first.len(), 300);
    assert!(
        started.elapsed().as_secs_f64() < 1.0,
        "took {:?}",
        started.elapsed()
    );
}

/// A huge title or address cannot push the result past its cap.
#[tokio::test]
async fn fetch_keeps_the_result_under_its_cap_with_huge_metadata() {
    let title = "T".repeat(500_000);
    let page =
        format!("<html><head><title>{title}</title></head><body><p>body text</p></body></html>");
    let server = web_server(move |_| Reply::new(200, "text/html", page.clone())).await;
    let url = format!("{}/page?q={}", server.base_url, "q".repeat(30_000));
    let outcome = fetch(&url, 0, mock_or_public).await;
    assert!(
        outcome.result.chars().count() <= fetch::RESULT_CAP,
        "{} chars",
        outcome.result.chars().count()
    );
    let result = parsed(&outcome);
    assert_eq!(result["text"], "body text");
    assert!(result["title"].as_str().unwrap().starts_with("TTT"));
    assert!(result["url"]
        .as_str()
        .unwrap()
        .starts_with(&server.base_url));
}

#[test]
fn fit_never_returns_more_than_the_cap() {
    let (result, take) = fit(100, 50, |_| "x".repeat(500));
    assert_eq!(take, 0);
    assert!(result.chars().count() <= 100, "{result}");
    assert!(serde_json::from_str::<Value>(&result).unwrap()["error"].is_string());
}

/// One deadline covers the whole fetch: slow redirect hops add up against it.
#[tokio::test]
async fn fetch_deadline_covers_every_redirect_hop() {
    let hop = Duration::from_millis(300);
    let server = web_server(move |target: &str| match target {
        "/a" => Reply::redirect("/b").after(hop),
        "/b" => Reply::redirect("/c").after(hop),
        _ => Reply::new(200, "text/plain", "arrived").after(hop),
    })
    .await;
    let client = fetch_client(mock_or_public).unwrap();
    let request = FetchRequest {
        url: Url::parse(&format!("{}/a", server.base_url)).unwrap(),
        offset: 0,
    };
    let deadline = Duration::from_millis(700);
    let started = std::time::Instant::now();
    let outcome = fetch::fetch_page_within(&client, request, mock_or_public, deadline).await;
    let elapsed = started.elapsed();
    let error = error_of(&outcome);
    assert!(error.contains("timed out"), "{error}");
    assert!(
        elapsed < deadline + Duration::from_millis(250),
        "took {elapsed:?}"
    );
}

/// Every link the result shows can be fetched: past the HTML link cap a link shows as its
/// text alone, and a text page offers the URLs in the part returned.
#[tokio::test]
async fn fetch_shows_only_links_it_can_open() {
    let links: String = (0..305)
        .map(|n| format!("<a href=\"/p/{n}\">{n}</a> "))
        .collect();
    let html = format!("<html><body><p>{links}<a href=\"/p/0\">again</a></p></body></html>");
    let lines: String = (0..1_500)
        .map(|n| format!("http://example.com/{n}\n"))
        .collect();
    let server = web_server(move |target: &str| match target {
        "/links" => Reply::new(200, "text/html", html.clone()),
        _ => Reply::new(200, "text/plain", lines.clone()),
    })
    .await;
    let base = &server.base_url;
    let page = fetch(&format!("{base}/links"), 0, mock_or_public).await;
    let text = parsed(&page)["text"].as_str().unwrap().to_owned();
    assert_eq!(page.urls.len(), 300);
    assert_eq!(page.urls[299], format!("{base}/p/299"));
    assert!(text.contains(&format!("[299]({base}/p/299)")));
    assert!(text.contains(" 300 301 302 303 304 "));
    assert!(!text.contains(&format!("{base}/p/300")));
    assert!(text.ends_with(&format!("[again]({base}/p/0)")));

    // 1,000 lines, about 22,000 characters, come in two parts.
    let first = fetch(&format!("{base}/list"), 0, mock_or_public).await;
    let part = parsed(&first)["text"].as_str().unwrap().to_owned();
    let shown: Vec<String> = urls_in(&part).collect();
    assert!(shown.len() > 300, "{}", shown.len());
    for url in &shown {
        assert!(first.urls.contains(url), "{url} shown but not offered");
    }
    assert!(!first.urls.contains(&"http://example.com/999".to_owned()));
    let next = parsed(&first)["next_offset"].as_u64().unwrap() as usize;
    let last = fetch(&format!("{base}/list"), next, mock_or_public).await;
    assert!(last.urls.contains(&"http://example.com/999".to_owned()));
}

/// Deeply nested HTML must not overflow the stack: the HTML-to-Markdown walk recurses
/// once per level, so a page nested past the limit is read as plain text instead. Runs on
/// a 2 MiB thread, the stack of a tokio worker.
#[test]
fn convert_survives_deep_nesting_on_a_small_stack() {
    let page = Url::parse("https://example.com/").unwrap();
    let cases = [
        "<table><tr><td>".repeat(500) + "deep text",
        "<span>".repeat(1_000) + "deep text",
        "<ul><li>".repeat(1_000) + "deep text",
        "<div>".repeat(2_000) + "deep text",
        "<b>".repeat(2_000) + "deep text",
        "<blockquote>".repeat(5_000) + "deep text",
        "<div>".repeat(20_000) + "deep text",
        "<div>".repeat(300) + "<script>steal()</script><div hidden>secret</div><p>deep text</p>",
    ];
    let handle = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            cases
                .iter()
                .map(|html| html::convert(html, &page))
                .map(|converted| (converted.text, converted.links))
                .collect::<Vec<_>>()
        })
        .unwrap();
    for (text, links) in handle.join().unwrap() {
        assert!(text.contains("deep text"), "{text}");
        assert!(
            !text.contains("steal") && !text.contains("secret"),
            "{text}"
        );
        assert!(links.is_empty(), "{links:?}");
    }

    // Just under the limit, every kind of nesting still converts to Markdown, links and all.
    let link = "<a href=\"/near\">near</a>";
    let near = [
        "<div>".repeat(250) + link,
        "<b>".repeat(250) + link,
        "<span>".repeat(250) + link,
        "<blockquote>".repeat(250) + link,
        "<ul><li>".repeat(125) + link,
        "<table><tr><td>".repeat(62) + link,
    ];
    let page = Url::parse("https://example.com/").unwrap();
    let handle = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            near.iter()
                .map(|html| html::convert(html, &page).links)
                .collect::<Vec<_>>()
        })
        .unwrap();
    for links in handle.join().unwrap() {
        assert_eq!(links, vec!["https://example.com/near".to_owned()]);
    }
}

/// An error result stays under the cap too, and shows a long URL cut short.
#[tokio::test]
async fn errors_stay_under_the_result_cap() {
    let cap = fetch::RESULT_CAP;
    let long = format!("https://example.com/?q={}", "q".repeat(30_000));
    let unseen = fetch_request(&json!({ "url": long }), &BTreeSet::new())
        .err()
        .unwrap();
    assert!(
        unseen.chars().count() < 1_000,
        "{} chars",
        unseen.chars().count()
    );
    let not_http = fetch_request(
        &json!({ "url": format!("ftp://{}", "x".repeat(30_000)) }),
        &BTreeSet::new(),
    );
    assert!(not_http.err().unwrap().chars().count() < 1_000);

    let server = web_server(|_| Reply::new(404, "text/plain", "gone")).await;
    let url = format!("{}/missing?q={}", server.base_url, "q".repeat(30_000));
    let missing = fetch(&url, 0, mock_or_public).await;
    assert!(
        error_of(&missing).contains("HTTP 404"),
        "{}",
        missing.result
    );
    assert!(
        missing.result.chars().count() < 1_000,
        "{} chars",
        missing.result.chars().count()
    );

    for message in ["x".repeat(100_000), "\u{1}\"".repeat(20_000)] {
        let result = WebOutcome::error(message).result;
        assert!(
            result.chars().count() <= cap,
            "{} chars",
            result.chars().count()
        );
        assert!(serde_json::from_str::<Value>(&result).unwrap()["error"].is_string());
    }
}

#[test]
fn clip_stays_within_max_including_the_ellipsis() {
    assert_eq!(clip("abcdef", 3), "ab…");
    assert_eq!(clip("abc", 3), "abc");
    assert_eq!(clip("ab", 3), "ab");
    assert_eq!(clip("abcd", 1), "…");
    assert_eq!(clip("abcd", 0), "");
    assert_eq!(clip("ééééé", 4).chars().count(), 4);
}
