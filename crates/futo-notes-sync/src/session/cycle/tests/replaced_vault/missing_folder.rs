use super::*;

/// The vault vanishes after the cycle's folder check. The push's checkpoint
/// save must not recreate it as a stub holding the full map: that stub passes
/// every later check, the next cycle's push deletes every note, and so does a
/// relaunch, which loads the same stub.
#[tokio::test]
async fn a_vault_folder_that_vanishes_mid_cycle_is_not_recreated_by_a_checkpoint() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    std::fs::write(root.0.join("b.md"), "beta").unwrap();
    let server = MutationServer::new();
    let state = session_on(
        &server,
        &[("a.md", "object-a", "alpha"), ("b.md", "object-b", "beta")],
    );
    let vanish = on_first_save(|root| std::fs::remove_dir_all(root).unwrap());
    let error = cycle_with(&state, &root.0, &vanish).await.unwrap_err();
    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;

    assert!(matches!(error, SyncErrorKind::VaultMissing(_)), "{error:?}");

    assert_eq!(deletes(&server), Vec::<String>::new());
    assert!(
        !root.0.exists(),
        "the checkpoint recreated the vault folder"
    );
}

/// The map in memory may not be this folder's, so a note that differs from it
/// is not an edit to upload.
#[tokio::test]
async fn a_checkpoint_that_cannot_be_read_stops_the_sync_before_it_sends_anything() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    std::fs::write(root.0.join("a.md"), "restored from a backup").unwrap();
    std::fs::remove_file(checkpoint::state_path(&root.0)).unwrap();
    std::fs::create_dir(checkpoint::state_path(&root.0)).unwrap();
    let sent = server.requests.lock().unwrap().len();

    let error = cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap_err();

    assert!(matches!(error, SyncErrorKind::Io(_)), "{error:?}");
    assert_eq!(server.requests.lock().unwrap().len(), sent);
}

/// The journal and `run_sync` see the cycle's own result, so a folder gone by
/// its last save fails the cycle, not only the session.
#[tokio::test]
async fn a_folder_gone_at_the_last_save_fails_the_cycle_as_missing() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    let held = state.lock().await.clone().unwrap();
    let saves = AtomicUsize::new(0);
    let vanish_at_the_pulls_save = move |root: &Path, state: &mut ConnectedState| {
        if saves.fetch_add(1, Ordering::Relaxed) == 1 {
            std::fs::remove_dir_all(root).unwrap();
        }
        checkpoint::save(root, state)
    };

    let Err(failure) = crate::sync::cycle_with_checkpoint(
        &held,
        &root.0,
        &|_: crate::sync::SyncProgress| {},
        &|_: &str| {},
        &vanish_at_the_pulls_save,
        &SyncRunJournal::disabled(),
    )
    .await
    else {
        panic!("a folder gone at the last save passed the cycle");
    };

    assert!(
        matches!(failure.kind, SyncErrorKind::VaultMissing(_)),
        "{}",
        failure.kind
    );
}

/// The folder may come back intact; reloading it as absent would lose the
/// fingerprint that recognises it and the server's 413 refusals for its files.
#[tokio::test]
async fn a_folder_gone_after_the_cycle_keeps_the_session_state() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    let before = {
        let mut held = state.lock().await;
        let held = held.as_mut().unwrap();
        held.oversize_skip.insert("big.md".into(), 42);
        held.checkpoint.clone()
    };
    let vanish = on_first_save(|root| std::fs::remove_dir_all(root).unwrap());
    std::fs::write(root.0.join("new.md"), "new").unwrap();

    let _ = cycle_with(&state, &root.0, &vanish).await;

    let held = state.lock().await.clone().unwrap();
    assert_eq!(held.checkpoint, before);
    assert_eq!(held.oversize_skip.get("big.md"), Some(&42));
}

/// A pull whose last save met a vanished folder leaves progress no checkpoint
/// holds; a backup restored before the next cycle must not meet it.
#[tokio::test]
async fn progress_a_vanished_folder_never_saved_is_not_kept_for_its_return() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let mut connected = connected();
    let server = MutationServer::with_remote_note(&connected.vault_key, "b.md", "beta");
    connected.base_url = server.base_url.clone();
    connected.max_version = 1;
    connected.pull_cursor = 1;
    connected
        .object_map
        .insert("a.md".into(), mapped("object-a", "alpha"));
    let state = Arc::new(Mutex::new(Some(connected.clone())));
    let vanish_at_the_pulls_last_save = |root: &Path, state: &mut ConnectedState| {
        if state.max_version == 2 {
            std::fs::remove_dir_all(root).unwrap();
        }
        checkpoint::save(root, state)
    };

    let result = cycle_with(&state, &root.0, &vanish_at_the_pulls_last_save).await;

    assert!(
        matches!(result, Err(SyncErrorKind::VaultMissing(_))),
        "{result:?}"
    );
    let held = state.lock().await.clone().unwrap();
    assert_eq!(
        (held.object_map, held.max_version),
        (connected.object_map, connected.max_version)
    );
}
