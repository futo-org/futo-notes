//! URL normalizing, the URLs found in text, and the seen-URL rule.
use super::*;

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

/// A URL with a user name or password, or on a port other than 80, 443 and 8080, never
/// joins the seen-URL list, is refused by fetch_page, and is refused as a redirect.
#[tokio::test]
async fn credentials_and_odd_ports_are_refused_everywhere() {
    let strict = StrictPorts::hold();
    for url in [
        "https://user:hunter2@example.com/",
        "https://user@example.com/",
        "https://:hunter2@example.com/",
        "https://example.com:8443/",
        "http://example.com:22/",
    ] {
        assert_eq!(normalize(url), None, "{url}");
        assert_eq!(urls_in(&format!("see {url} now")).count(), 0, "{url}");
    }
    for url in [
        "https://example.com:8080/a",
        "http://example.com:80/",
        "https://example.com:443/",
        "http://example.com:443/",
    ] {
        assert!(normalize(url).is_some(), "{url}");
    }
    let seen = BTreeSet::new();
    let url = "https://user:hunter2@example.com/";
    let credentials = fetch_request(&json!({ "url": url }), &seen).err().unwrap();
    assert!(
        credentials.contains("user name or password"),
        "{credentials}"
    );
    assert!(!credentials.contains("hunter2"), "{credentials}");
    let url = "https://example.com:8443/";
    let port = fetch_request(&json!({ "url": url }), &seen).err().unwrap();
    assert!(port.contains("port 8443"), "{port}");

    let server = web_server(|target: &str| match target {
        "/credentials" => Reply::redirect("http://user:hunter2@127.0.0.1:1/x"),
        "/port" => Reply::redirect("http://127.0.0.1:22/x"),
        "/same" => Reply::redirect("/arrive"),
        _ => Reply::new(200, "text/plain", "arrived"),
    })
    .await;
    let base = &server.base_url;
    let credentials = error_of(&fetch(&format!("{base}/credentials"), 0, mock_or_public).await);
    assert!(
        credentials.contains("user name or password"),
        "{credentials}"
    );
    let port = error_of(&fetch(&format!("{base}/port"), 0, mock_or_public).await);
    assert!(port.contains("port 22"), "{port}");
    // A redirect may keep the port of the page asked for, which fetch_request checked.
    let same = fetch(&format!("{base}/same"), 0, mock_or_public).await;
    assert_eq!(parsed(&same)["text"], "arrived", "{}", same.result);
    drop(strict);
    assert_eq!(
        server.paths(),
        vec!["/credentials", "/port", "/same", "/arrive"]
    );
}
