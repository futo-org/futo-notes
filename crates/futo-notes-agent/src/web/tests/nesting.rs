//! Pages nested too deeply for html5ever's tree builder, which slows with the square of
//! the depth, and sloppy pages that only look deep to a quick count.
use super::*;

/// On a 2 MiB thread, like a tokio worker; returns (text, links, seconds) per page.
fn convert_all(pages: Vec<String>) -> Vec<(String, Vec<String>, f64)> {
    let page = Url::parse("https://example.com/").unwrap();
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            pages
                .iter()
                .map(|html| {
                    let started = std::time::Instant::now();
                    let converted = html::convert(html, &page);
                    let seconds = started.elapsed().as_secs_f64();
                    (converted.text, converted.links, seconds)
                })
                .collect()
        })
        .unwrap()
        .join()
        .unwrap()
}

/// About 2 MB (the fetch limit) of nesting reads as plain text in well under a second,
/// even in a debug build.
#[test]
fn a_two_megabyte_nest_converts_quickly() {
    let pages = vec![
        "<div>".repeat(400_000) + "deep text",
        "<div/>".repeat(350_000) + "deep text",
        "<b>".repeat(600_000) + "deep text",
        "<ul><li>".repeat(250_000) + "deep text",
        "<table><tr><td>".repeat(130_000) + "deep text",
    ];
    for (text, links, seconds) in convert_all(pages) {
        assert!(
            text.ends_with("deep text"),
            "{}",
            &text[text.len().saturating_sub(80)..]
        );
        assert!(links.is_empty(), "{links:?}");
        assert!(seconds < 1.0, "took {seconds:.2} s");
    }
}

/// Elements the parser closes by itself, void and self-closing SVG elements, and markup
/// inside a script do not count as nesting: such pages still convert with their links.
#[test]
fn flat_sloppy_pages_keep_their_links() {
    let end = "<a href=\"/end\">end</a>";
    let pages = vec![
        "<p>para".repeat(1_000) + end,
        "<ul>".to_owned() + &"<li>item".repeat(1_000) + end,
        "<dl>".to_owned() + &"<dt>term<dd>def".repeat(1_000) + end,
        "<table>".to_owned() + &"<tr><td>a<td>b".repeat(1_000) + "</table>" + end,
        "<a href=\"/x\">x".repeat(1_000) + end,
        "<select>".to_owned() + &"<option>o".repeat(1_000) + "</select>" + end,
        "<svg>".to_owned() + &"<path d=\"M0\"/>".repeat(1_000) + "</svg>" + end,
        "<script>".to_owned() + &"'<div>'+".repeat(1_000) + "1</script>" + end,
        "<br><img src=x><hr>".repeat(1_000) + end,
        "<div>".repeat(200) + end,
    ];
    for (text, links, _) in convert_all(pages) {
        assert!(
            links.contains(&"https://example.com/end".to_owned()),
            "{links:?} {}",
            &text[text.len().saturating_sub(80)..]
        );
    }
}

/// Converting a page runs off the async worker: on a one-thread runtime, another task
/// keeps running while a 2 MB page converts.
#[tokio::test(flavor = "current_thread")]
async fn conversion_does_not_stall_the_runtime() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    let page = "<div>".repeat(400_000) + "deep text";
    let server = web_server(move |_| Reply::new(200, "text/html", page.clone())).await;
    let longest_gap_ms = Arc::new(AtomicU64::new(0));
    let gaps = longest_gap_ms.clone();
    let ticker = tokio::spawn(async move {
        let mut last = std::time::Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let gap = last.elapsed().as_millis() as u64;
            gaps.fetch_max(gap, Ordering::Relaxed);
            last = std::time::Instant::now();
        }
    });
    let outcome = fetch(&format!("{}/deep", server.base_url), 0, mock_or_public).await;
    // Let the ticker wake once more, to record a gap the conversion caused.
    tokio::time::sleep(Duration::from_millis(20)).await;
    ticker.abort();
    assert!(parsed(&outcome)["text"]
        .as_str()
        .unwrap()
        .ends_with("deep text"));
    let longest = longest_gap_ms.load(Ordering::Relaxed);
    assert!(longest < 150, "the runtime stalled for {longest} ms");
}
