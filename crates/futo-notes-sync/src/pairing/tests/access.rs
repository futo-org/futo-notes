//! Devices & access: the session list, its removable rule, and removal.

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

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
    assert_eq!(list.sessions[0].expires_at, "2027-02-17T11:00:00Z");
    assert_eq!(list.sessions[0].user_agent, "ua");
    assert_eq!(list.sessions[1].access, SessionAccess::Read);
    // Self-hosted: a password device would sign straight back in.
    assert!(!list.sessions[0].removable);
    assert!(list.sessions[1].removable);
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

/// On hosted, Devices & access is the account's devices list: every row is
/// removable, this device's included (that one is a sign-out).
#[tokio::test]
async fn on_hosted_every_session_is_removable() {
    let server = server_with_sessions().await;
    Mock::given(method("GET"))
        .and(path("/api/invites"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"invites": []})))
        .mount(&server)
        .await;

    let list = hosted(&server).await.access_list().await.unwrap();

    assert!(list.sessions.iter().all(|session| session.removable));
    assert!(list.sessions[0].current);
}

/// A hosted server from before pairing lists sessions without `kind` or
/// `access`: each is a device with full access.
#[tokio::test]
async fn an_old_hosted_session_row_is_a_full_device() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/sessions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"sessions": [{
                "id": "s1", "created_at": "2026-11-19T10:00:00Z",
                "last_used_at": "2026-11-19T11:00:00Z", "expires_at": "2027-02-17T11:00:00Z",
                "user_agent": "ua", "device_name": null, "current": true,
            }]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/invites"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"invites": []})))
        .mount(&server)
        .await;

    let list = hosted(&server).await.access_list().await.unwrap();

    assert!(list.pairing);
    assert_eq!(list.sessions[0].kind, SessionKind::Device);
    assert_eq!(list.sessions[0].access, SessionAccess::Full);
    assert_eq!(list.sessions[0].ip, None);
}

/// On hosted another device can be removed here; this device's own session
/// cannot, because removing it is a sign-out (`HostedSetup::revoke_session`).
#[tokio::test]
async fn on_hosted_remove_access_ends_another_device_but_not_this_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/sessions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"sessions": [
                session_json("me", "device", "full", true),
                session_json("laptop", "device", "full", false),
            ]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/sessions/laptop"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let session = hosted(&server).await;

    session.remove_access("laptop").await.unwrap();
    assert_eq!(
        session.remove_access("me").await.unwrap_err(),
        PairingError::Forbidden
    );
    server.verify().await;
}

/// A refused token means a password retry for a password session, and the
/// hosted "sign in again" state for a hosted one — never a password retry.
#[tokio::test]
async fn a_refused_token_is_access_removed_or_sign_in_again_by_session_kind() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/invites/inv-1"))
        .respond_with(refusal(401, "invalid_session"))
        .mount(&server)
        .await;

    assert_eq!(
        connected(&server)
            .await
            .invite_status("inv-1")
            .await
            .unwrap_err(),
        PairingError::AccessRemoved
    );
    assert_eq!(
        hosted(&server)
            .await
            .invite_status("inv-1")
            .await
            .unwrap_err(),
        PairingError::SignInAgain
    );
}

/// A hosted server from before pairing has no invites route: Devices &
/// access still lists its devices, removable, with no invites.
#[tokio::test]
async fn a_server_without_invites_still_lists_its_sessions() {
    let server = server_with_sessions().await;
    Mock::given(method("GET"))
        .and(path("/api/invites"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let list = hosted(&server).await.access_list().await.unwrap();

    assert!(!list.pairing);
    assert!(list.invites.is_empty());
    assert_eq!(list.sessions.len(), 2);
    assert!(list.sessions.iter().all(|session| session.removable));
}
