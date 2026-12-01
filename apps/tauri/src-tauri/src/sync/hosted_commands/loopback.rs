//! The desktop's sign-in redirect: a one-shot HTTP listener on loopback
//! (RFC 8252 section 7.3; ADR 0014, decision 1).
//!
//! A sign-in binds `127.0.0.1` on a port the OS picks, asks the engine for a
//! sign-in whose redirect is `http://127.0.0.1:<port>/sign-in`, and waits for
//! the browser to come back there. The one `GET /sign-in` that belongs to this
//! sign-in is answered with a "return to FUTO Notes" page and handed to
//! `HostedSetup::complete_sign_in`; then the listener closes. It never goes
//! through the `futonotes://` deep-link dispatcher, which sends every URL to
//! the license handler.
//!
//! What may reach it, and what each gets:
//!
//! - Anything but `GET /sign-in` (a favicon, a `POST`, a proxy's absolute
//!   form) gets a bare 404 or 405 and the listener keeps waiting.
//! - A `GET /sign-in` whose `state` is not this sign-in's (a stale browser
//!   tab, a page on the web guessing the port) gets a bare 400. The engine
//!   refuses it before anything is sent and leaves the sign-in in progress
//!   alone, and so does this: the listener keeps waiting for the real one.
//! - Every other answer ends the sign-in, whatever the engine said: the code
//!   is spent or the provider refused, and the app says which.
//!
//! The listener reads the URL from the request line only, never the `Host`
//! header, and answers no request with anything secret, so a rebinding page
//! that reaches it learns nothing. Each connection is read on its own task,
//! with a timeout and a cap on how many at once, so a client that connects and
//! says nothing holds up nothing else. It gives up after [`SIGN_IN_TIMEOUT`],
//! the API's own login window, and forgets the sign-in in progress. Stopping it
//! while a redirect is being completed lets that completion finish.
//!
//! The browser's return carries a one-time code, and only Rust ever sees it:
//! the webview learns how the sign-in ended, never the URL or a token.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futo_notes_sync::{HostedError, HostedSetup};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, Semaphore};

use crate::sync::frontend_contract::{HostedErrorOutput, HostedSessionOutput, ReturnPageInput};

/// How long the browser has to come back: the API's `oidc_state` cookie, which
/// the callback needs, lives ten minutes.
pub(crate) const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// A request head larger than this is not a browser returning from a sign-in.
/// Generous, because a browser sends every cookie it holds for `127.0.0.1`
/// whatever the port, and other local servers set some.
const REQUEST_HEAD_LIMIT: usize = 32 * 1024;

/// How long one connection may take to send its request head.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Connections read at once. Each is read on its own, so one that opens and
/// says nothing holds up no other; past this many the newest is closed, which
/// a browser retries.
const MAX_READING: usize = 16;

/// The pause after a failed `accept`, so a persistent failure (no file
/// descriptors left) does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);

/// The path every app redirect uses (`futo_notes_sync::loopback_redirect_uri`).
const REDIRECT_PATH: &str = "/sign-in";

/// Where one desktop sign-in has got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SignInState {
    Waiting,
    SignedIn(HostedSessionOutput),
    Failed(HostedErrorOutput),
    Cancelled,
    TimedOut,
}

/// Whether the listener is completing a redirect, which stopping must not cut
/// short: by then the code may be spent and the session half kept.
#[derive(Default)]
struct Phase {
    completing: bool,
    stopped: bool,
}

/// A sign-in waiting on the browser: the listener's task and where it got to.
pub(crate) struct LoopbackSignIn {
    /// The URL the browser was sent to; `None` for a sign-in resumed after a
    /// restart, which never had it in this process. The debug-only test
    /// sign-in follows it in place of a browser.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    pub(crate) start_url: Option<String>,
    state: Arc<watch::Sender<SignInState>>,
    phase: Arc<Mutex<Phase>>,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl LoopbackSignIn {
    pub(crate) fn subscribe(&self) -> watch::Receiver<SignInState> {
        self.state.subscribe()
    }

    /// Closes the listener. A sign-in still waiting ends as cancelled; one
    /// that already ended keeps its outcome for whoever is still awaiting it.
    ///
    /// A redirect already being completed is let finish: this answers with
    /// its outcome to await instead, and the listener stops after it.
    pub(crate) fn stop(self) -> Option<watch::Receiver<SignInState>> {
        let mut phase = self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        phase.stopped = true;
        if phase.completing {
            return Some(self.state.subscribe());
        }
        drop(phase);
        self.task.abort();
        cancel_if_waiting(&self.state);
        None
    }
}

fn cancel_if_waiting(state: &watch::Sender<SignInState>) {
    state.send_if_modified(|state| {
        let waiting = *state == SignInState::Waiting;
        if waiting {
            *state = SignInState::Cancelled;
        }
        waiting
    });
}

/// Binds the listener: `port` 0 for a new sign-in, or the port a sign-in begun
/// before a restart asked the browser to return to.
pub(crate) async fn bind(port: u16) -> std::io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// Starts waiting for the browser on `listener`, for the sign-in `setup` has
/// in progress.
pub(crate) fn listen(
    listener: TcpListener,
    setup: Arc<HostedSetup>,
    device_name: String,
    page: ReturnPageInput,
    start_url: Option<String>,
) -> LoopbackSignIn {
    let state = Arc::new(watch::Sender::new(SignInState::Waiting));
    let phase = Arc::new(Mutex::new(Phase::default()));
    let task = tauri::async_runtime::spawn(serve(
        listener,
        setup,
        device_name,
        page,
        Arc::clone(&state),
        Arc::clone(&phase),
    ));
    LoopbackSignIn {
        start_url,
        state,
        phase,
        task,
    }
}

async fn serve(
    listener: TcpListener,
    setup: Arc<HostedSetup>,
    device_name: String,
    page: ReturnPageInput,
    state: Arc<watch::Sender<SignInState>>,
    phase: Arc<Mutex<Phase>>,
) {
    let deadline = tokio::time::sleep(SIGN_IN_TIMEOUT);
    tokio::pin!(deadline);
    let Ok(origin) = listener
        .local_addr()
        .map(|address| format!("http://127.0.0.1:{}", address.port()))
    else {
        state.send_replace(SignInState::Failed(HostedErrorOutput::Network {
            reason: "the sign-in listener has no address".into(),
        }));
        return;
    };
    let reading = Arc::new(Semaphore::new(MAX_READING));
    let (redirects, mut arrived) = mpsc::channel::<(TcpStream, String)>(MAX_READING);
    loop {
        let (mut stream, target) = tokio::select! {
            _ = &mut deadline => {
                // Best-effort: the browser can no longer finish it either way.
                let _ = setup.cancel_sign_in().await;
                state.send_replace(SignInState::TimedOut);
                return;
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        // Over the cap the connection is dropped, closing it.
                        if let Ok(permit) = Arc::clone(&reading).try_acquire_owned() {
                            let redirects = redirects.clone();
                            tokio::spawn(async move {
                                if let Some(redirect) = redirect_target(stream).await {
                                    let _ = redirects.send(redirect).await;
                                }
                                drop(permit);
                            });
                        }
                    }
                    Err(_) => tokio::time::sleep(ACCEPT_BACKOFF).await,
                }
                continue;
            }
            Some(redirect) = arrived.recv() => redirect,
        };
        {
            let mut phase = phase.lock().unwrap_or_else(PoisonError::into_inner);
            if phase.stopped {
                return;
            }
            phase.completing = true;
        }
        let callback = format!("{origin}{target}");
        match setup.complete_sign_in(&callback, &device_name).await {
            Err(HostedError::SignInMismatch) => {
                respond(&mut stream, "400 Bad Request", None).await;
                let mut phase = phase.lock().unwrap_or_else(PoisonError::into_inner);
                phase.completing = false;
                if phase.stopped {
                    cancel_if_waiting(&state);
                    return;
                }
            }
            outcome => {
                respond(&mut stream, "200 OK", Some(&page)).await;
                state.send_replace(match outcome {
                    Ok(session) => SignInState::SignedIn(session.into()),
                    Err(error) => SignInState::Failed(error.into()),
                });
                return;
            }
        }
    }
}

/// Reads one request and answers it unless it is a `GET /sign-in`, whose
/// stream and origin-form target come back for the caller to answer.
async fn redirect_target(mut stream: TcpStream) -> Option<(TcpStream, String)> {
    let head = match tokio::time::timeout(READ_TIMEOUT, read_head(&mut stream)).await {
        Ok(Head::Read(head)) => head,
        Ok(Head::TooLarge) => {
            respond(&mut stream, "431 Request Header Fields Too Large", None).await;
            return None;
        }
        Ok(Head::Closed) | Err(_) => return None,
    };
    match parse_request_line(&head) {
        Request::SignIn(target) => Some((stream, target)),
        Request::WrongMethod => {
            respond(&mut stream, "405 Method Not Allowed", None).await;
            None
        }
        Request::Elsewhere => {
            respond(&mut stream, "404 Not Found", None).await;
            None
        }
    }
}

enum Head {
    Read(String),
    TooLarge,
    /// Closed early, or not text.
    Closed,
}

/// The request head, up to the blank line.
async fn read_head(stream: &mut TcpStream) -> Head {
    let mut head = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        let Ok(read) = stream.read(&mut chunk).await else {
            return Head::Closed;
        };
        if read == 0 {
            return Head::Closed;
        }
        if head.len() + read > REQUEST_HEAD_LIMIT {
            return Head::TooLarge;
        }
        head.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8(head).map_or(Head::Closed, Head::Read)
}

#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// A `GET` for the redirect path, with its origin-form target.
    SignIn(String),
    WrongMethod,
    Elsewhere,
}

fn parse_request_line(head: &str) -> Request {
    let line = head.lines().next().unwrap_or_default();
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Request::Elsewhere;
    };
    if !version.starts_with("HTTP/1.") {
        return Request::Elsewhere;
    }
    // Origin form only: an absolute target names a host this listener does
    // not take from anyone.
    let path = target.split('?').next().unwrap_or_default();
    if !target.starts_with('/') || path != REDIRECT_PATH {
        return Request::Elsewhere;
    }
    if method != "GET" {
        return Request::WrongMethod;
    }
    Request::SignIn(target.to_owned())
}

async fn respond(stream: &mut TcpStream, status: &str, page: Option<&ReturnPageInput>) {
    let (content_type, body) = match page {
        Some(page) => ("text/html; charset=utf-8", return_page(page)),
        None => ("text/plain; charset=utf-8", String::new()),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    // The browser may already have gone; the sign-in's outcome stands.
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// The page the browser lands on, all of it escaped catalog text.
fn return_page(page: &ReturnPageInput) -> String {
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title><style>\
         body{{font:16px/1.5 system-ui,sans-serif;max-width:32rem;margin:4rem auto;padding:0 1rem;text-align:center}}\
         @media (prefers-color-scheme:dark){{body{{background:#111;color:#eee}}}}\
         </style></head><body><h1>{title}</h1><p>{body}</p></body></html>",
        lang = escape(&page.lang),
        title = escape(&page.title),
        body = escape(&page.body),
    )
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_get_for_the_redirect_path_is_the_redirect() {
        assert_eq!(
            parse_request_line("GET /sign-in?code=c&state=s HTTP/1.1\r\nHost: x\r\n\r\n"),
            Request::SignIn("/sign-in?code=c&state=s".into())
        );
        assert_eq!(
            parse_request_line("GET /sign-in HTTP/1.0\r\n\r\n"),
            Request::SignIn("/sign-in".into())
        );
        assert_eq!(
            parse_request_line("POST /sign-in?code=c HTTP/1.1\r\n\r\n"),
            Request::WrongMethod
        );
        for elsewhere in [
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
            "GET /sign-in/extra?code=c HTTP/1.1\r\n\r\n",
            "GET http://127.0.0.1:1/sign-in?code=c HTTP/1.1\r\n\r\n",
            "GET /sign-in?code=c HTTP/2\r\n\r\n",
            "GET /sign-in?code=c\r\n\r\n",
            "",
        ] {
            assert_eq!(
                parse_request_line(elsewhere),
                Request::Elsewhere,
                "{elsewhere:?}"
            );
        }
    }

    #[test]
    fn the_return_page_escapes_what_it_is_given() {
        let page = return_page(&ReturnPageInput {
            lang: "en\"><script>".into(),
            title: "<b>Signed in</b>".into(),
            body: "Tom & Jerry's".into(),
        });
        assert!(page.contains("&lt;b&gt;Signed in&lt;/b&gt;"));
        assert!(page.contains("Tom &amp; Jerry&#39;s"));
        assert!(!page.contains("<script>"));
    }

    #[tokio::test]
    async fn the_listener_binds_loopback_on_a_port_the_os_picks() {
        let (listener, port) = bind(0).await.unwrap();
        assert_ne!(port, 0);
        assert!(listener.local_addr().unwrap().ip().is_loopback());
    }

    /// What reaches the listener before the real redirect is answered and
    /// leaves it waiting; the redirect itself is answered with the page.
    #[tokio::test]
    async fn strays_are_answered_and_the_redirect_gets_the_page() {
        let (listener, port) = bind(0).await.unwrap();
        let send = |request: &'static str| async move {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            stream
        };
        let client = send("GET /favicon.ico HTTP/1.1\r\n\r\n").await;
        let accepted = listener.accept().await.unwrap().0;
        assert!(redirect_target(accepted).await.is_none());
        assert!(read_all(client).await.starts_with("HTTP/1.1 404"));

        let client = send("GET /sign-in?code=c&state=s HTTP/1.1\r\nHost: evil\r\n\r\n").await;
        let accepted = listener.accept().await.unwrap().0;
        let (mut stream, target) = redirect_target(accepted).await.unwrap();
        assert_eq!(target, "/sign-in?code=c&state=s");
        let page = ReturnPageInput {
            lang: "en".into(),
            title: "Return to FUTO Notes".into(),
            body: "You can close this tab.".into(),
        };
        respond(&mut stream, "200 OK", Some(&page)).await;
        let answer = read_all(client).await;
        assert!(answer.starts_with("HTTP/1.1 200"));
        assert!(answer.contains("Cache-Control: no-store"));
        assert!(answer.contains("Return to FUTO Notes"));
    }

    /// More than a browser would send is answered, not left hanging.
    #[tokio::test]
    async fn an_oversized_request_is_answered_431() {
        let (listener, port) = bind(0).await.unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let cookie = "a".repeat(REQUEST_HEAD_LIMIT);
        client
            .write_all(format!("GET /sign-in HTTP/1.1\r\nCookie: {cookie}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let accepted = listener.accept().await.unwrap().0;
        assert!(redirect_target(accepted).await.is_none());
        assert!(read_all(client).await.starts_with("HTTP/1.1 431"));
    }

    async fn read_all(mut stream: TcpStream) -> String {
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }
}
