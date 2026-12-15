//! Size, time and result-length limits.
use super::*;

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
