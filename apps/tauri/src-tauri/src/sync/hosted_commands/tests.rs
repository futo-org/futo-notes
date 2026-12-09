//! The attempt and the scan the desktop holds between commands.

use super::*;
use crate::sync::frontend_contract::{HostedSessionOutput, ReturnPageInput};

/// Every step that needs an attempt says so as a variant, rather than
/// panicking or reporting a network failure that never happened.
#[test]
fn a_step_before_sign_in_began_reports_not_signed_in() {
    let state = HostedSetupState::default();
    assert!(matches!(
        state.current().err(),
        Some(HostedErrorOutput::NotSignedIn)
    ));
}

/// Pressing "Log in with FUTO" again replaces the attempt rather than
/// leaving two in flight.
#[test]
fn beginning_again_replaces_the_attempt() {
    let state = HostedSetupState::default();
    state.replace(Arc::new(
        HostedSetup::at("https://one.example").expect("setup"),
    ));
    state.replace(Arc::new(
        HostedSetup::at("https://two.example").expect("setup"),
    ));
    assert_eq!(
        state.current().expect("an attempt").server_url(),
        "https://two.example"
    );
}

/// Confirming without having scanned anything has nothing to post, and is
/// refused rather than reaching the relay with whatever was last there.
#[test]
fn confirming_before_a_scan_has_nothing_to_send() {
    let state = HostedSetupState::default();
    assert!(matches!(
        state.held_scan().err(),
        Some(HostedErrorOutput::PairingNotStarted)
    ));
}

/// A scan is held for exactly one confirmation. Pointing the camera
/// somewhere else replaces it, and a confirmation spends it — so a stale
/// sheet cannot re-post a vault key.
#[test]
fn a_held_scan_is_replaced_by_the_next_one_and_spent_by_a_confirm() {
    let state = HostedSetupState::default();
    let setup = HostedSetup::at("https://pairing.example").expect("setup");
    let code = |name: &str| {
        format!(
            concat!(
                r#"{{"futo_notes_pairing":2,"id":"pairing-1","#,
                r#""public_key":"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc","#,
                r#""code_secret":"CAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAg","#,
                r#""device_name":"{}","platform":"desktop"}}"#,
            ),
            name
        )
    };

    state.hold_scan(
        setup
            .complete_pairing(&code("Kitchen laptop"))
            .expect("scan"),
    );
    assert_eq!(
        state.held_scan().expect("held").device_name(),
        "Kitchen laptop"
    );

    state.hold_scan(setup.complete_pairing(&code("Studio iMac")).expect("scan"));
    assert_eq!(
        state.held_scan().expect("held").device_name(),
        "Studio iMac"
    );

    state.forget_scan();
    assert!(state.held_scan().is_err());
}

/// The webview learns who is signed in and never the token (ADR 0014; plan
/// M3), in debug builds too.
#[test]
fn the_session_the_webview_sees_carries_no_token() {
    let shown = serde_json::to_value(HostedSessionOutput::from(futo_notes_sync::HostedSession {
        user_id: "u".into(),
        email: "e@example.test".into(),
        name: "n".into(),
        token: "secret-session-token".into(),
    }))
    .unwrap();
    assert_eq!(
        shown,
        serde_json::json!({"userId": "u", "email": "e@example.test", "name": "n"})
    );
}

#[test]
fn this_computer_is_named_with_its_os() {
    let name = crate::device_identity::computer_name();
    assert!(
        name.ends_with(" (macOS)") || name.ends_with(" (Windows)") || name.ends_with(" (Linux)")
    );
    assert!(!name.starts_with(' '), "{name}");
    assert!(!name.split(" (").next().unwrap().contains('.'), "{name}");
}

// ── The loopback listener, end to end against the engine ─────────────────

/// Just enough of a secret store for a sign-in in progress.
#[derive(Default)]
struct PendingOnly(std::sync::Mutex<Option<String>>);

impl futo_notes_sync::VaultSecrets for PendingOnly {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        Ok(None)
    }
    fn set_vault_key(&self, _: &[u8; 32]) -> Result<(), String> {
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), String> {
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_session_token(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_session_token(&self) -> Result<(), String> {
        Ok(())
    }
    fn pending_sign_in(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set_pending_sign_in(&self, pending: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(pending.to_owned());
        Ok(())
    }
    fn delete_pending_sign_in(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), String> {
        Ok(())
    }
}

fn return_page() -> ReturnPageInput {
    ReturnPageInput {
        lang: "en".into(),
        title: "Return to FUTO Notes".into(),
        body: "You can close this tab.".into(),
    }
}

/// A sign-in listening on loopback, against a server nobody runs: every
/// outcome below is decided before a request would be sent.
async fn listening() -> (loopback::LoopbackSignIn, u16, String) {
    let setup = Arc::new(
        HostedSetup::at("http://127.0.0.1:9")
            .unwrap()
            .with_secrets(Arc::new(PendingOnly::default())),
    );
    let (listener, port) = loopback::bind(0).await.unwrap();
    let url = setup
        .begin_sign_in(&futo_notes_sync::loopback_redirect_uri(port), false)
        .await
        .unwrap();
    let state = url::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .unwrap();
    let sign_in = loopback::listen(listener, setup, "test".into(), return_page(), Some(url));
    (sign_in, port, state)
}

async fn visit(port: u16, target: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    stream
        .write_all(format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

/// A redirect that is not this sign-in's is turned away and changes nothing;
/// the browser's real return ends the sign-in with the provider's answer and
/// gets the page, and the listener is gone afterwards.
#[tokio::test]
async fn only_this_sign_ins_redirect_ends_it() {
    let (sign_in, port, state) = listening().await;
    let mut outcome = sign_in.subscribe();

    let stray = visit(port, "/sign-in?code=c&state=someone-elses").await;
    assert!(stray.starts_with("HTTP/1.1 400"), "{stray}");
    assert_eq!(*outcome.borrow(), loopback::SignInState::Waiting);

    let back = visit(port, &format!("/sign-in?error=access_denied&state={state}")).await;
    assert!(back.starts_with("HTTP/1.1 200"), "{back}");
    assert!(back.contains("Return to FUTO Notes"));
    let ended = outcome
        .wait_for(|state| *state != loopback::SignInState::Waiting)
        .await
        .unwrap()
        .clone();
    assert_eq!(
        ended,
        loopback::SignInState::Failed(HostedErrorOutput::SignInRefused {
            error: "access_denied".into()
        })
    );
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .is_err());
}

/// Leaving the wait closes the port, and whoever is awaiting it hears
/// "cancelled" rather than hanging.
#[tokio::test]
async fn stopping_a_waiting_sign_in_closes_its_port() {
    let (sign_in, port, _) = listening().await;
    let outcome = sign_in.subscribe();
    assert!(
        sign_in.stop().is_none(),
        "nothing was being completed, so there is nothing to wait for"
    );
    assert_eq!(*outcome.borrow(), loopback::SignInState::Cancelled);
    // Give the aborted task a moment to drop its listener.
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the listener on {port} is still accepting after stop");
}

/// A release build syncs with its baked address only: the webview cannot point
/// this vault's secrets anywhere else. A debug build takes what it is given,
/// which is how the harness reaches a local stack.
#[test]
fn only_a_debug_build_takes_a_server_from_the_webview() {
    let baked = "https://notes.futo.cloud";
    assert_eq!(chosen_server(false, baked, None).unwrap(), baked);
    assert_eq!(
        chosen_server(false, baked, Some("https://notes.futo.cloud/")).unwrap(),
        "https://notes.futo.cloud/"
    );
    assert!(matches!(
        chosen_server(false, baked, Some("https://evil.example")),
        Err(HostedErrorOutput::NotHosted { .. })
    ));
    assert_eq!(
        chosen_server(true, baked, Some("http://127.0.0.1:3225")).unwrap(),
        "http://127.0.0.1:3225"
    );
}
