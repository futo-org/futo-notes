use super::*;

fn refusing(message: &'static str) -> Arc<RootGuard> {
    Arc::new(move |_: &Path| Err(message.to_owned()))
}

/// The guard is the first thing every entry point asks, before the network
/// (an unreachable server here would otherwise answer with an HTTP error)
/// and before the folder.
#[tokio::test]
async fn every_entry_point_asks_the_root_guard_before_touching_anything() {
    let root = std::env::temp_dir().join(format!("futo-guard-entries-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("note.md"), "body").unwrap();
    let session = SyncSession::new();
    session.set_root_guard(refusing("not yours"));

    let refused = |result: Result<(), SyncErrorKind>| {
        assert!(
            matches!(&result, Err(SyncErrorKind::FolderRefused(m)) if m == "not yours"),
            "{result:?}"
        );
    };
    refused(
        session
            .connect(&root, "http://127.0.0.1:1", "password")
            .await
            .map(|_| ()),
    );
    refused(
        session
            .resume(
                &root,
                ResumeCredentials {
                    server_url: "http://127.0.0.1:1".into(),
                    token: "token".into(),
                    user_id: "user".into(),
                    collection_id: "collection".into(),
                    password: "password".into(),
                },
            )
            .await,
    );
    refused(
        session
            .connect_hosted(
                &root,
                HostedCredentials {
                    server_url: "http://127.0.0.1:1".into(),
                    token: "token".into(),
                    user_id: "user".into(),
                    collection_id: "collection".into(),
                    vault_key: [3; 32],
                    regional_storage: None,
                },
            )
            .await,
    );
    assert!(!session.is_connected().await);

    *session.state.lock().await = Some(ConnectedState::new(
        "http://127.0.0.1:1".into(),
        "token".into(),
        "user".into(),
        "collection".into(),
        [3; 32],
    ));
    refused(
        session
            .sync(&root, &|_: crate::sync::SyncProgress| {}, &|_: &str| {})
            .await
            .map(|_| ()),
    );
    // Disconnect still ends the session, but writes nothing into the folder.
    refused(session.disconnect(&root).await);
    assert!(!session.is_connected().await);

    let names: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["note.md"]);
    let _ = std::fs::remove_dir_all(&root);
}
