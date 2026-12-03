//! A loopback proxy in front of the real server that forwards every request,
//! streaming the reply (the live event stream passes through), but can hold
//! one update: once armed, the next `PUT` on a blob object reaches the server,
//! which commits it, and its reply waits in the proxy until the test releases
//! it — the moment an app is backgrounded with its upload in flight.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub(crate) struct HeldReply {
    pub(crate) uri: String,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    armed: AtomicBool,
    held: Notify,
    release: Notify,
}

impl HeldReply {
    /// Holds the reply to the next update `PUT`.
    pub(crate) fn hold_next_put(&self) {
        self.shared.armed.store(true, Ordering::SeqCst);
    }

    /// Waits until the server has committed the held update (answered 2xx).
    pub(crate) async fn held(&self) {
        tokio::time::timeout(Duration::from_secs(15), self.shared.held.notified())
            .await
            .expect("no update PUT reached the proxy");
    }

    /// Lets the held reply go on to the client (if it is still listening).
    pub(crate) fn release(&self) {
        self.shared.release.notify_one();
    }
}

pub(crate) async fn proxy(server: &str) -> HeldReply {
    let upstream = server
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind proxy");
    let uri = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Shared::default());
    let task_shared = shared.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let upstream = upstream.clone();
            let shared = task_shared.clone();
            tokio::spawn(async move {
                let _ = relay(client, &upstream, &shared).await;
            });
        }
    });
    HeldReply { uri, shared }
}

fn is_update_put(request_line: &str) -> bool {
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let route = parts
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();
    method == "PUT" && route.contains("/blob-objects/") && !route.ends_with("/batch")
}

/// One request per connection: the forwarded request asks the server to close
/// after answering, so the server's reply tells the client the same.
async fn relay(mut client: TcpStream, upstream: &str, shared: &Shared) -> std::io::Result<()> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let read = client.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_owned();
    let mut forwarded = format!("{request_line}\r\n");
    let mut body_len = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            body_len = value.trim().parse().unwrap_or(0);
        }
        if name.eq_ignore_ascii_case("connection") || name.eq_ignore_ascii_case("keep-alive") {
            continue;
        }
        forwarded.push_str(line);
        forwarded.push_str("\r\n");
    }
    forwarded.push_str("Connection: close\r\n\r\n");
    let mut body = raw[head_end + 4..].to_vec();
    while body.len() < body_len {
        let read = client.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }

    let mut server = TcpStream::connect(upstream).await?;
    server.write_all(forwarded.as_bytes()).await?;
    server.write_all(&body).await?;
    let hold = is_update_put(&request_line) && shared.armed.swap(false, Ordering::SeqCst);
    if !hold {
        tokio::io::copy(&mut server, &mut client).await?;
        return client.shutdown().await;
    }
    let mut response = Vec::new();
    server.read_to_end(&mut response).await?;
    if response.starts_with(b"HTTP/1.1 2") {
        shared.held.notify_one();
        shared.release.notified().await;
    } else {
        // Not committed: pass it on and hold the next update instead.
        shared.armed.store(true, Ordering::SeqCst);
    }
    client.write_all(&response).await?;
    client.shutdown().await
}
