//! Parameter-count lookups against a local stand-in for the Hugging Face model API.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futo_notes_agent::{cached_model_sizes, fetch_model_sizes, http_client, ModelSize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct Server {
    base_url: String,
    paths: Arc<Mutex<Vec<String>>>,
    peak: Arc<AtomicUsize>,
}

/// Answers by repo name: `big` 27.8B, `renamed` redirects to `big`, `nosafetensors` has no
/// count, `gone` 404, `flaky` 503. Every answer waits a little so lookups overlap.
async fn server() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let paths = Arc::new(Mutex::new(Vec::new()));
    let peak = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(AtomicUsize::new(0));
    let (seen, top) = (paths.clone(), peak.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let (seen, top, live) = (seen.clone(), top.clone(), live.clone());
            tokio::spawn(async move {
                let now = live.fetch_add(1, Ordering::SeqCst) + 1;
                top.fetch_max(now, Ordering::SeqCst);
                let mut buffer = vec![0u8; 4096];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buffer[..read]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                seen.lock().unwrap().push(path.clone());
                tokio::time::sleep(Duration::from_millis(30)).await;
                let repo = path
                    .trim_start_matches("/api/models/")
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_owned();
                let (status, extra, body) = match repo.as_str() {
                    "org/big" | "org/n0" | "org/n1" | "org/n2" | "org/n3" | "org/n4" | "org/n5"
                    | "org/n6" | "org/n7" | "org/n8" | "org/n9" => (
                        "200 OK",
                        String::new(),
                        r#"{"safetensors":{"total":27781427952}}"#.to_owned(),
                    ),
                    "org/renamed" => (
                        "307 Temporary Redirect",
                        "Location: /api/models/org/big?expand%5B%5D=safetensors\r\n".to_owned(),
                        String::new(),
                    ),
                    "org/nosafetensors" => ("200 OK", String::new(), r#"{"id":"x"}"#.to_owned()),
                    "org/gone" => ("404 Not Found", String::new(), "{}".to_owned()),
                    _ => ("503 Service Unavailable", String::new(), String::new()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
                live.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Server {
        base_url,
        paths,
        peak,
    }
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| format!("org/{name}")).collect()
}

fn labels(sizes: &[ModelSize]) -> Vec<(String, String)> {
    sizes
        .iter()
        .map(|size| (size.hugging_face_id.clone(), size.label.clone()))
        .collect()
}

#[tokio::test]
async fn looks_up_counts_caches_them_and_retries_only_failures() {
    let server = server().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache/model-sizes.json");
    let client = http_client().unwrap();
    let wanted = ids(&["big", "renamed", "nosafetensors", "gone", "flaky", "big"]);
    let mut with_bad = wanted.clone();
    with_bad.push("not a repo".to_owned());

    let sizes = fetch_model_sizes(&client, &server.base_url, &with_bad, &cache, 1_000).await;
    assert_eq!(
        labels(&sizes),
        [
            ("org/big".to_owned(), "27.8B".to_owned()),
            ("org/renamed".to_owned(), "27.8B".to_owned()),
        ]
    );
    assert_eq!(sizes[0].parameters, 27_781_427_952);
    assert_eq!(labels(&cached_model_sizes(&cache)), labels(&sizes));
    let first = server.paths.lock().unwrap().clone();
    // big once (deduplicated) plus once more behind the redirect.
    assert_eq!(first.len(), 6, "{first:?}");
    assert!(first
        .iter()
        .all(|path| path.ends_with("?expand[]=safetensors")
            || path.ends_with("?expand%5B%5D=safetensors")));

    server.paths.lock().unwrap().clear();
    let again = fetch_model_sizes(&client, &server.base_url, &wanted, &cache, 2_000).await;
    assert_eq!(labels(&again), labels(&sizes));
    assert_eq!(
        *server.paths.lock().unwrap(),
        ["/api/models/org/flaky?expand[]=safetensors"],
        "only the failed lookup is asked again"
    );

    server.paths.lock().unwrap().clear();
    let month_later = 2_000 + 30 * 86_400;
    fetch_model_sizes(&client, &server.base_url, &wanted, &cache, month_later).await;
    let mut asked = server.paths.lock().unwrap().clone();
    asked.sort();
    assert_eq!(
        asked,
        [
            "/api/models/org/flaky?expand[]=safetensors",
            "/api/models/org/gone?expand[]=safetensors",
            "/api/models/org/nosafetensors?expand[]=safetensors",
        ],
        "a repo with no count is asked again after thirty days"
    );
}

#[tokio::test]
async fn keeps_at_most_six_lookups_in_flight() {
    let server = server().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("model-sizes.json");
    let client = http_client().unwrap();
    let wanted = ids(&["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9"]);
    let sizes = fetch_model_sizes(&client, &server.base_url, &wanted, &cache, 1).await;
    assert_eq!(sizes.len(), 10);
    let peak = server.peak.load(Ordering::SeqCst);
    assert!((2..=6).contains(&peak), "peak {peak}");
}
