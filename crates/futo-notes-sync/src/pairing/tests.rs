//! Pairing against an in-process stub of the server's routes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use futo_notes_core::e2ee::{invite_link, parse_invite_link, seal_invite_vault_key, InviteKeys};
use serde_json::{json, Value};
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const VAULT_KEY: [u8; 32] = [7; 32];

fn temp_root() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "futo-pairing-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

async fn connected_to(base: String) -> SyncSession {
    let session = SyncSession::new();
    let root = temp_root();
    session
        .connect_hosted(
            &root,
            HostedCredentials {
                server_url: base,
                token: "device-token".into(),
                user_id: "user".into(),
                collection_id: "collection".into(),
                vault_key: VAULT_KEY,
                regional_storage: None,
            },
        )
        .await
        .unwrap();
    let _ = std::fs::remove_dir_all(root);
    session
}

async fn connected(server: &MockServer) -> SyncSession {
    connected_to(server.uri()).await
}

fn document(pairing: Option<u32>) -> Value {
    let mut document = json!({"name": "futo-notes", "version": "v0.8.0", "auth_mode": "password"});
    if let Some(version) = pairing {
        document["pairing"] = json!({ "version": version });
    }
    document
}

async fn server_with(pairing: Option<u32>) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(document(pairing)))
        .mount(&server)
        .await;
    server
}

fn session_json(id: &str, kind: &str, access: &str, current: bool) -> Value {
    json!({
        "id": id, "kind": kind, "access": access, "device_name": format!("{id} name"),
        "created_at": "2026-11-19T10:00:00Z", "last_used_at": "2026-11-19T11:00:00Z",
        "expires_at": "2027-02-17T11:00:00Z", "ip": "203.0.113.9", "user_agent": "ua",
        "current": current,
    })
}

fn invite_json(id: &str, status: &str, session: Option<Value>) -> Value {
    json!({
        "id": id, "access": "write", "created_at": "2026-11-19T10:00:00Z",
        "expires_at": "2026-11-19T10:30:00Z", "status": status,
        "used_at": session.as_ref().map(|_| "2026-11-19T10:05:00Z"),
        "session": session,
    })
}

fn refusal(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({"code": code, "error": code}))
}

/// No request this test's server saw carries `secret`, in its URL or body.
async fn never_sent(server: &MockServer, secret: &str) {
    for request in server.received_requests().await.unwrap() {
        assert!(!String::from_utf8_lossy(&request.body).contains(secret));
        assert!(!request.url.as_str().contains(secret));
    }
}

#[tokio::test]
async fn an_invite_carries_a_link_whose_secret_the_server_never_sees() {
    let server = server_with(Some(1)).await;
    Mock::given(method("POST"))
        .and(path("/api/invites"))
        .and(header("authorization", "Bearer device-token"))
        .and(body_partial_json(json!({"access": "read"})))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_json(json!({"invite": invite_json("inv-1", "pending", None)})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let session = connected(&server).await;

    let invite = session.create_invite(PairingAccess::Read).await.unwrap();

    assert_eq!(invite.id, "inv-1");
    assert_eq!(invite.expires_at, "2026-11-19T10:30:00Z");
    let link = parse_invite_link(&invite.link).unwrap();
    assert_eq!(link.base_url, server.uri());
    let posted = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|request| request.method.as_str() == "POST")
        .unwrap();
    let body: Value = serde_json::from_slice(&posted.body).unwrap();
    assert_eq!(body["token"], link.token.as_str());
    let sealed = body["sealed_key"].as_str().unwrap();
    assert_eq!(
        futo_notes_core::e2ee::open_invite_vault_key(&link.secret, &link.token, sealed).unwrap(),
        VAULT_KEY
    );
    never_sent(&server, &link.secret).await;
    assert!(!format!("{invite:?}").contains(&link.secret));
}

#[tokio::test]
async fn a_server_without_pairing_v1_is_too_old_and_nothing_is_created() {
    for pairing in [None, Some(2)] {
        let server = server_with(pairing).await;
        Mock::given(method("POST"))
            .and(path("/api/invites"))
            .respond_with(ResponseTemplate::new(201))
            .expect(0)
            .mount(&server)
            .await;
        let session = connected(&server).await;

        assert_eq!(
            session
                .create_invite(PairingAccess::Write)
                .await
                .unwrap_err(),
            PairingError::ServerTooOld
        );
        server.verify().await;
    }
}

#[tokio::test]
async fn every_session_call_needs_a_connection() {
    let session = SyncSession::new();
    assert_eq!(
        session
            .create_invite(PairingAccess::Read)
            .await
            .unwrap_err(),
        PairingError::NotConnected
    );
    assert_eq!(
        session.invite_status("x").await.unwrap_err(),
        PairingError::NotConnected
    );
    assert_eq!(
        session.cancel_invite("x").await.unwrap_err(),
        PairingError::NotConnected
    );
    assert_eq!(
        session.access_list().await.unwrap_err(),
        PairingError::NotConnected
    );
    assert_eq!(
        session.remove_access("x").await.unwrap_err(),
        PairingError::NotConnected
    );
}

#[tokio::test]
async fn invite_status_maps_every_status() {
    let server = MockServer::start().await;
    let agent = session_json("agent-1", "agent", "write", false);
    for (id, body) in [
        ("p", invite_json("p", "pending", None)),
        ("u", invite_json("u", "used", Some(agent))),
        ("g", invite_json("g", "used", None)),
        ("c", invite_json("c", "cancelled", None)),
        ("e", invite_json("e", "expired", None)),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/invites/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "invite": body })))
            .mount(&server)
            .await;
    }
    let session = connected(&server).await;

    assert_eq!(
        session.invite_status("p").await.unwrap(),
        InviteStatus::Pending
    );
    let InviteStatus::Used {
        session: Some(used_by),
    } = session.invite_status("u").await.unwrap()
    else {
        panic!("not used with a session");
    };
    assert_eq!(used_by.id, "agent-1");
    assert_eq!(used_by.kind, SessionKind::Agent);
    assert_eq!(used_by.access, SessionAccess::Write);
    assert_eq!(used_by.device_name.as_deref(), Some("agent-1 name"));
    assert_eq!(used_by.ip.as_deref(), Some("203.0.113.9"));
    assert_eq!(
        session.invite_status("g").await.unwrap(),
        InviteStatus::Used { session: None }
    );
    assert_eq!(
        session.invite_status("c").await.unwrap(),
        InviteStatus::Cancelled
    );
    assert_eq!(
        session.invite_status("e").await.unwrap(),
        InviteStatus::Expired
    );
}

#[tokio::test]
async fn refusals_map_to_the_variant_a_shell_acts_on() {
    let server = MockServer::start().await;
    for (id, response) in [
        ("missing", refusal(404, "not_found")),
        ("revoked", refusal(401, "invalid_session")),
        ("agent", refusal(403, "forbidden_for_access")),
        ("broken", refusal(500, "internal")),
    ] {
        Mock::given(path(format!("/api/invites/{id}")))
            .respond_with(response)
            .mount(&server)
            .await;
    }
    let session = connected(&server).await;

    assert_eq!(
        session.invite_status("missing").await.unwrap_err(),
        PairingError::InviteInvalid
    );
    assert_eq!(
        session.cancel_invite("missing").await.unwrap_err(),
        PairingError::InviteInvalid
    );
    assert_eq!(
        session.invite_status("revoked").await.unwrap_err(),
        PairingError::AccessRemoved
    );
    assert_eq!(
        session.invite_status("agent").await.unwrap_err(),
        PairingError::Forbidden
    );
    assert!(matches!(
        session.invite_status("broken").await.unwrap_err(),
        PairingError::Server(message) if message.starts_with("HTTP 500")
    ));
}

#[tokio::test]
async fn a_dead_server_is_a_network_error() {
    let session = connected_to("http://127.0.0.1:1".into()).await;
    assert!(matches!(
        session.access_list().await.unwrap_err(),
        PairingError::Network(_)
    ));
    assert!(matches!(
        server_info("http://127.0.0.1:1").await.unwrap_err(),
        PairingError::Network(_)
    ));
}

#[tokio::test]
async fn cancel_is_a_delete() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/invites/inv-1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    connected(&server)
        .await
        .cancel_invite("inv-1")
        .await
        .unwrap();
    server.verify().await;
}

async fn server_with_sessions() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/sessions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"sessions": [
                session_json("me", "device", "full", true),
                session_json("agent-1", "agent", "read", false),
            ]})),
        )
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn the_access_list_is_sessions_and_pending_invites() {
    let server = server_with_sessions().await;
    Mock::given(method("GET"))
        .and(path("/api/invites"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"invites": [
            invite_json("inv-2", "pending", None),
        ]})))
        .mount(&server)
        .await;

    let list = connected(&server).await.access_list().await.unwrap();

    assert_eq!(list.sessions.len(), 2);
    assert!(list.sessions[0].current);
    assert_eq!(list.sessions[0].kind, SessionKind::Device);
    assert_eq!(list.sessions[0].access, SessionAccess::Full);
    assert_eq!(list.sessions[1].access, SessionAccess::Read);
    assert_eq!(
        list.invites,
        vec![PendingInvite {
            id: "inv-2".into(),
            access: PairingAccess::Write,
            created_at: "2026-11-19T10:00:00Z".into(),
            expires_at: "2026-11-19T10:30:00Z".into(),
        }]
    );
}

#[tokio::test]
async fn remove_access_ends_an_agent_and_refuses_a_device() {
    let server = server_with_sessions().await;
    Mock::given(method("DELETE"))
        .and(path("/api/sessions/agent-1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let session = connected(&server).await;

    session.remove_access("agent-1").await.unwrap();
    assert_eq!(
        session.remove_access("me").await.unwrap_err(),
        PairingError::Forbidden
    );
    // Already gone is already removed.
    session.remove_access("someone-else").await.unwrap();
    server.verify().await;
}

#[tokio::test]
async fn server_info_reports_version_and_pairing() {
    let server = server_with(Some(1)).await;
    assert_eq!(
        server_info(&server.uri()).await.unwrap(),
        ServerInfo {
            version: "v0.8.0".into(),
            auth_mode: "password".into(),
            pairing: true,
        }
    );
    let old = server_with(None).await;
    assert!(!server_info(&old.uri()).await.unwrap().pairing);
}

async fn redeemable(keys: &InviteKeys, sealed_key: &str) -> MockServer {
    let server = server_with(Some(1)).await;
    Mock::given(method("POST"))
        .and(path("/api/invites/redeem"))
        .and(body_partial_json(
            json!({"token": keys.token, "device_name": "agent on box"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "token": "agent-token",
            "user": {"id": "user-1", "email": "", "name": ""},
            "collection_id": "collection-1",
            "access": "read",
            "sealed_key": sealed_key,
        })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn redeeming_yields_credentials_that_connect_without_a_password() {
    let keys = InviteKeys::generate();
    let sealed = seal_invite_vault_key(&keys.secret, &keys.token, &VAULT_KEY).unwrap();
    let server = redeemable(&keys, &sealed).await;
    let link = invite_link(&server.uri(), &keys.token, &keys.secret);

    let paired = redeem_invite(&format!("  '{link}'\n"), "  agent on box ")
        .await
        .unwrap();

    assert_eq!(paired.server_url, server.uri());
    assert_eq!(paired.token, "agent-token");
    assert_eq!(paired.user_id, "user-1");
    assert_eq!(paired.collection_id, "collection-1");
    assert_eq!(paired.access, PairingAccess::Read);
    assert_eq!(paired.vault_key, VAULT_KEY);
    never_sent(&server, &keys.secret).await;
    let shown = format!("{paired:?}");
    assert!(!shown.contains("agent-token"), "{shown}");

    let root = temp_root();
    let session = SyncSession::new();
    session.connect_hosted(&root, paired.into()).await.unwrap();
    assert_eq!(session.snapshot().await.unwrap().token, "agent-token");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_spent_invite_is_invalid() {
    let keys = InviteKeys::generate();
    let server = server_with(Some(1)).await;
    Mock::given(method("POST"))
        .and(path("/api/invites/redeem"))
        .respond_with(refusal(404, "invite_invalid"))
        .mount(&server)
        .await;
    let link = invite_link(&server.uri(), &keys.token, &keys.secret);

    assert_eq!(
        redeem_invite(&link, "agent").await.unwrap_err(),
        PairingError::InviteInvalid
    );
}

#[tokio::test]
async fn redeeming_on_an_old_server_is_too_old_and_spends_nothing() {
    let keys = InviteKeys::generate();
    let server = server_with(None).await;
    Mock::given(method("POST"))
        .and(path("/api/invites/redeem"))
        .respond_with(ResponseTemplate::new(404))
        .expect(0)
        .mount(&server)
        .await;
    let link = invite_link(&server.uri(), &keys.token, &keys.secret);

    assert_eq!(
        redeem_invite(&link, "agent").await.unwrap_err(),
        PairingError::ServerTooOld
    );
    server.verify().await;
}

#[tokio::test]
async fn a_bad_link_is_refused_before_any_request() {
    for link in ["", "https://example.net/pair/short#short", "not a link"] {
        assert_eq!(
            redeem_invite(link, "agent").await.unwrap_err(),
            PairingError::LinkInvalid
        );
    }
}

/// A sealed key that does not open leaves no session behind on the server.
#[tokio::test]
async fn an_unopenable_key_is_a_crypto_error_and_logs_the_session_out() {
    let keys = InviteKeys::generate();
    let other = InviteKeys::generate();
    let sealed = seal_invite_vault_key(&other.secret, &keys.token, &VAULT_KEY).unwrap();
    let server = redeemable(&keys, &sealed).await;
    Mock::given(method("POST"))
        .and(path("/api/auth/logout"))
        .and(header("authorization", "Bearer agent-token"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let link = invite_link(&server.uri(), &keys.token, &keys.secret);

    assert!(matches!(
        redeem_invite(&link, "agent on box").await.unwrap_err(),
        PairingError::Crypto(_)
    ));
    server.verify().await;
}

#[test]
fn a_device_identity_is_trimmed_cut_to_the_server_limit_and_dropped_when_empty() {
    assert_eq!(DeviceIdentity::new("", "  "), None);
    assert_eq!(
        DeviceIdentity::new("  Laptop ", ""),
        Some(DeviceIdentity {
            name: Some("Laptop".into()),
            id: None
        })
    );
    let long = "é".repeat(150);
    let identity = DeviceIdentity::new(&long, &long).unwrap();
    assert_eq!(identity.name.unwrap().chars().count(), 100);
    assert_eq!(identity.id.unwrap().chars().count(), 100);
}

/// The identity is process-global; this is the only test that sets it, and
/// nothing else in this binary matches a login body.
#[tokio::test]
async fn login_names_the_device_once_an_identity_is_set() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/password/login"))
        .and(body_partial_json(json!({
            "password": "pw", "device_name": "Laptop", "device_id": "device-123",
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"user": {"id": "u"}, "token": "t"})),
        )
        .expect(1)
        .mount(&server)
        .await;

    set_device_identity("Laptop", "device-123");
    let login = crate::server::Http::new(&server.uri())
        .unwrap()
        .login("password", "pw")
        .await;
    set_device_identity("", "");

    assert_eq!(login.unwrap(), ("u".to_owned(), "t".to_owned()));
    server.verify().await;
}
