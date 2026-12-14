//! Pages as text: HTML conversion, plain text, parts, redirects and links.
use super::*;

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
        "/to-section" => Reply::redirect("/final#section"),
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
    // A redirect to a #fragment offers the page in the form fetch_page compares.
    let section = fetch(&format!("{base}/to-section"), 0, mock_or_public).await;
    assert_eq!(parsed(&section)["url"], format!("{base}/final"));
    let seen: BTreeSet<String> = section.urls.into_iter().collect();
    let again = json!({ "url": format!("{base}/final#section") });
    assert!(fetch_request(&again, &seen).is_ok(), "{seen:?}");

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
