use super::*;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn disconnect_revokes_the_bearer_session_before_forgetting_it() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/logout"))
        .and(header("authorization", "Bearer session-token"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let root = std::env::temp_dir().join(format!("sync-disconnect-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir(&root).unwrap();
    let sync = SyncSession::new();
    *sync.state.lock().await = Some(ConnectedState::new(
        server.uri(),
        "session-token".into(),
        "user".into(),
        "collection".into(),
        [0; 32],
    ));

    sync.disconnect(&root).await.unwrap();

    assert!(!sync.is_connected().await);
    server.verify().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn failed_logout_still_disconnects_locally() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/logout"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;
    let root = std::env::temp_dir().join(format!("sync-disconnect-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir(&root).unwrap();
    let sync = SyncSession::new();
    *sync.state.lock().await = Some(ConnectedState::new(
        server.uri(),
        "session-token".into(),
        "user".into(),
        "collection".into(),
        [0; 32],
    ));

    sync.disconnect(&root).await.unwrap();

    assert!(!sync.is_connected().await);
    server.verify().await;
    std::fs::remove_dir_all(root).unwrap();
}
