//! Scripted OpenRouter stand-in plus vault and listener helpers.
pub mod http;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futo_notes_agent::{AgentConfig, AgentEvent, AgentListener, AgentSession, Conversation, Phase};
use futo_notes_store::LocalNoteStore;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub enum Step {
    /// One TCP write, then a short pause so the next write arrives as its own read.
    Send(String),
    /// Keep the connection open until the client closes it.
    Hold,
}

pub struct Script {
    pub status: u16,
    pub steps: Vec<Step>,
}

pub struct Stand {
    pub base_url: String,
    requests: Arc<Mutex<Vec<Value>>>,
    closed: Arc<AtomicBool>,
    /// What GET /endpoints/zdr answers; served without using a script.
    pub zdr: Arc<Mutex<Value>>,
}

/// The zero-retention listing the stand serves by default: test/model has one strict
/// endpoint and one with Safety Retention.
pub fn zdr_listing() -> Value {
    let row = |tag: &str, retained: bool| {
        json!({"model_id": "test/model", "tag": tag, "safety_retention": retained,
               "supported_parameters": ["tools"]})
    };
    json!({"data": [row("strict-provider", false), row("retaining-provider", true)]})
}

impl Stand {
    pub fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }

    pub async fn wait_closed(&self) {
        while !self.closed.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// Serves one script per incoming connection, in order.
pub async fn stand(scripts: Vec<Script>) -> Stand {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let closed = Arc::new(AtomicBool::new(false));
    let zdr = Arc::new(Mutex::new(zdr_listing()));
    let scripts = Arc::new(Mutex::new(VecDeque::from(scripts)));
    let (seen, flag, listing) = (requests.clone(), closed.clone(), zdr.clone());
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(serve(
                socket,
                scripts.clone(),
                seen.clone(),
                flag.clone(),
                listing.clone(),
            ));
        }
    });
    Stand {
        base_url,
        requests,
        closed,
        zdr,
    }
}

async fn serve(
    mut socket: TcpStream,
    scripts: Arc<Mutex<VecDeque<Script>>>,
    requests: Arc<Mutex<Vec<Value>>>,
    closed: Arc<AtomicBool>,
    zdr: Arc<Mutex<Value>>,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head_len, body_len) = loop {
        let Ok(read) = socket.read(&mut chunk).await else {
            return;
        };
        if read == 0 {
            return;
        }
        buffer.extend_from_slice(&chunk[..read]);
        let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&buffer[..end]).to_lowercase();
        if head.starts_with("get ") && head.lines().next().unwrap_or("").contains("/endpoints/zdr")
        {
            let body = zdr.lock().unwrap().to_string();
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
            return;
        }
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        break (end + 4, length);
    };
    let script = scripts.lock().unwrap().pop_front();
    while buffer.len() < head_len + body_len {
        let Ok(read) = socket.read(&mut chunk).await else {
            return;
        };
        if read == 0 {
            return;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let body = serde_json::from_slice(&buffer[head_len..head_len + body_len]).unwrap();
    requests.lock().unwrap().push(body);

    let Some(script) = script else {
        let reply =
            "HTTP/1.1 500 Error\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{}";
        let _ = socket.write_all(reply.as_bytes()).await;
        return;
    };
    let kind = if script.status == 200 {
        "text/event-stream"
    } else {
        "application/json"
    };
    let head = format!(
        "HTTP/1.1 {} Status\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n",
        script.status
    );
    if socket.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    for step in script.steps {
        match step {
            Step::Send(text) => {
                if socket.write_all(text.as_bytes()).await.is_err() || socket.flush().await.is_err()
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Step::Hold => {
                while socket.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
                closed.store(true, Ordering::SeqCst);
                return;
            }
        }
    }
}

pub fn sse(json: &str) -> String {
    format!("data: {json}\n\n")
}

pub fn keepalive() -> String {
    ": OPENROUTER PROCESSING\n\n".to_owned()
}

pub fn done() -> String {
    sse("[DONE]")
}

/// A chunk with one `choices[0].delta` and an optional finish reason.
pub fn chunk(delta: Value, finish: Option<&str>) -> String {
    sse(&json!({
        "id": "gen-1",
        "model": "test/model",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
    })
    .to_string())
}

/// The closing frame: it repeats the finish reason and carries usage.
pub fn usage_frame(finish: &str) -> String {
    sse(&json!({
        "id": "gen-1",
        "model": "test/model",
        "choices": [{"index": 0, "delta": {"content": ""}, "finish_reason": finish}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "cost": 0.0001},
    })
    .to_string())
}

pub fn script(frames: Vec<String>) -> Script {
    Script {
        status: 200,
        steps: frames.into_iter().map(Step::Send).collect(),
    }
}

pub fn text_reply(parts: &[&str]) -> Script {
    let mut frames: Vec<String> = parts
        .iter()
        .map(|part| chunk(json!({"content": part}), None))
        .collect();
    frames.push(chunk(json!({}), Some("stop")));
    frames.push(usage_frame("stop"));
    frames.push(done());
    script(frames)
}

/// One tool call whose `arguments` arrive as the given fragments, one write each,
/// with a keep-alive comment after the header chunk and after every fragment.
pub fn tool_call(id: &str, name: &str, fragments: &[&str]) -> Script {
    let header = json!({"tool_calls": [{"index": 0, "id": id, "type": "function",
        "function": {"name": name, "arguments": ""}}]});
    let mut frames = vec![chunk(header, None), keepalive()];
    for fragment in fragments {
        let delta = json!({"tool_calls": [{"index": 0, "function": {"arguments": fragment}}]});
        frames.push(chunk(delta, None));
        frames.push(keepalive());
    }
    frames.push(chunk(json!({}), Some("tool_calls")));
    frames.push(usage_frame("tool_calls"));
    frames.push(done());
    script(frames)
}

/// A temp vault holding the given `(note id, text)` files. Never bootstrapped.
pub fn vault(files: &[(&str, &str)]) -> (TempDir, Arc<LocalNoteStore>) {
    let dir = tempfile::tempdir().unwrap();
    for (id, text) in files {
        let path = note_path(dir.path(), id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let store = Arc::new(LocalNoteStore::new(dir.path().to_path_buf()));
    (dir, store)
}

/// Where note `id` lives under `root`, by the canonical rule.
pub fn note_path(root: &Path, id: &str) -> std::path::PathBuf {
    futo_notes_core::files::safe_note_path(root, id).unwrap()
}

pub fn note_on_disk(root: &Path, id: &str) -> Option<String> {
    std::fs::read_to_string(note_path(root, id)).ok()
}

#[derive(Default)]
pub struct Recorder {
    events: Mutex<Vec<AgentEvent>>,
    notify: Notify,
    /// What a shell would have on disk: every save-before-apply JSON, in order.
    saved: Mutex<Vec<String>>,
    /// Set: save-before-apply fails, as a full disk would.
    pub fail_save: AtomicBool,
    /// Some(n): every save after the first n fails.
    pub saves_left: Mutex<Option<usize>>,
    /// Milliseconds save-before-apply takes, to stop a run while it applies.
    pub save_delay_ms: std::sync::atomic::AtomicU64,
}

impl AgentListener for Recorder {
    fn on_event(&self, event: AgentEvent) {
        self.events.lock().unwrap().push(event);
        self.notify.notify_one();
    }

    fn save_before_apply(
        &self,
        _conversation_id: String,
        conversation_json: String,
    ) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(
            self.save_delay_ms.load(Ordering::SeqCst),
        ));
        if self.fail_save.load(Ordering::SeqCst) {
            return Err("no space left on device".to_owned());
        }
        if let Some(left) = self.saves_left.lock().unwrap().as_mut() {
            if *left == 0 {
                return Err("no space left on device".to_owned());
            }
            *left -= 1;
        }
        self.saved.lock().unwrap().push(conversation_json);
        Ok(())
    }
}

impl Recorder {
    pub fn all(&self) -> Vec<AgentEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn saved(&self) -> Vec<String> {
        self.saved.lock().unwrap().clone()
    }

    /// The `n`th (1-based) event matching `pred`, waiting for it if needed.
    pub async fn wait_for_nth(&self, n: usize, pred: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        loop {
            let found = self.all().into_iter().filter(|e| pred(e)).nth(n - 1);
            if let Some(event) = found {
                return event;
            }
            self.notify.notified().await;
        }
    }

    pub async fn wait_for(&self, pred: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        self.wait_for_nth(1, pred).await
    }
}

pub fn session(store: Arc<LocalNoteStore>, stand: &Stand, recorder: Arc<Recorder>) -> AgentSession {
    let session = AgentSession::open(
        store,
        Conversation::new(1),
        recorder,
        tokio::runtime::Handle::current(),
    );
    let mut config = AgentConfig::new(
        "test-key".to_owned(),
        "test/model".to_owned(),
        "Thursday, 10 December 2026".to_owned(),
    );
    config.base_url = stand.base_url.clone();
    session.set_config(config);
    session
}

/// Polls until the session reports `phase`; the phase is observed, not events.
pub async fn wait_phase(session: &AgentSession, phase: Phase) {
    while session.phase() != phase {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
