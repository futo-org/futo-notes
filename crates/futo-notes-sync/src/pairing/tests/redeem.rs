//! Redeeming an invite, and what the server says it is.

use super::*;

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
    assert_eq!(paired.storage_refresh_token, None);
    assert!(!paired.regional());
    never_sent(&server, &keys.secret).await;
    let shown = format!("{paired:?}");
    assert!(!shown.contains("agent-token"), "{shown}");

    let root = temp_root();
    let session = SyncSession::new();
    session
        .connect_hosted(&root, paired.into_hosted(None))
        .await
        .unwrap();
    assert_eq!(session.snapshot().await.unwrap().token, "agent-token");
    let _ = std::fs::remove_dir_all(root);
}

/// A server that keeps blobs in a region (hosted) hands the agent a storage
/// refresh token, which the credentials carry; without one the agent could
/// never move a note, so the session is ended and the server is too old.
#[tokio::test]
async fn redeeming_on_a_regional_server_carries_the_storage_refresh_token() {
    for (token, expected) in [(Some("refresh-1"), Ok(())), (None, Err(()))] {
        let keys = InviteKeys::generate();
        let sealed = seal_invite_vault_key(&keys.secret, &keys.token, &VAULT_KEY).unwrap();
        let server = MockServer::start().await;
        let mut document = document(Some(1));
        document["blob_storage"] = json!("regional");
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;
        let mut answer = json!({
            "token": "agent-token", "user": {"id": "user-1"},
            "collection_id": "collection-1", "access": "write", "sealed_key": sealed,
        });
        if let Some(token) = token {
            answer["storage_refresh_token"] = json!(token);
        }
        Mock::given(method("POST"))
            .and(path("/api/invites/redeem"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/auth/logout"))
            .respond_with(ResponseTemplate::new(204))
            .expect(if expected.is_ok() { 0 } else { 1 })
            .mount(&server)
            .await;
        let link = invite_link(&server.uri(), &keys.token, &keys.secret);

        let redeemed = redeem_invite(&link, "agent").await;

        match expected {
            Ok(()) => {
                let paired = redeemed.unwrap();
                assert!(paired.regional());
                assert_eq!(paired.storage_refresh_token.as_deref(), Some("refresh-1"));
                assert!(!format!("{paired:?}").contains("refresh-1"));
            }
            Err(()) => assert_eq!(redeemed.unwrap_err(), PairingError::ServerTooOld),
        }
        server.verify().await;
    }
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
