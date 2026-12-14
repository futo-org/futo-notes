use super::*;

/// A pull checkpoint installed but not made durable is still the session's
/// own: the failure is reported, never rerun away as a swapped folder.
#[cfg(unix)]
#[tokio::test]
async fn a_pull_checkpoint_that_lands_then_fails_is_reported_not_read_as_a_swap() {
    let mut reported = 0;
    for call in 1..=8 {
        let root = TempRoot::new();
        let mut connected = connected();
        let server = MutationServer::with_remote_note(&connected.vault_key, "a.md", "alpha");
        connected.base_url = server.base_url.clone();
        let state = Arc::new(Mutex::new(Some(connected)));
        futo_notes_core::files::vault_fs::fail_directory_sync_on_call(call);

        if let Err(error) = cycle_with(&state, &root.0, &checkpoint::save).await {
            assert_ne!(
                error.to_string(),
                "Your notes folder changed while syncing. Sync again."
            );
            reported += 1;
        }
    }
    assert!(reported > 0, "no directory sync failure surfaced");
}

/// Every save failed, so no checkpoint holds the map and an emptied folder
/// would look like its own: the session drops the map instead.
#[tokio::test]
async fn a_map_no_checkpoint_holds_is_dropped_before_it_can_delete() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    let refuse = |_: &Path, _: &mut ConnectedState| Err("disk full".to_owned());
    let _ = cycle_with(&state, &root.0, &refuse).await;

    empty_folder(&root.0);
    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;

    assert_eq!(deletes(&server), Vec::<String>::new());
}

/// The session's own check passed, but the folder changed before the cycle
/// began: nothing is sent against the old map.
#[tokio::test]
async fn a_cycle_given_a_map_the_folder_no_longer_holds_sends_nothing() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    let held = state.lock().await.clone().unwrap();
    std::fs::write(root.0.join("a.md"), "restored from a backup").unwrap();
    std::fs::write(checkpoint::state_path(&root.0), "a restored checkpoint").unwrap();
    let sent = server.requests.lock().unwrap().len();

    let failure = crate::sync::cycle_with_checkpoint(
        &held,
        &root.0,
        &|_: crate::sync::SyncProgress| {},
        &|_: &str| {},
        &checkpoint::save,
        &SyncRunJournal::disabled(),
    )
    .await
    .unwrap_err();

    assert_eq!(
        failure.kind.to_string(),
        "Your notes folder changed while syncing. Sync again."
    );
    assert_eq!(server.requests.lock().unwrap().len(), sent);
}

/// A pending create no checkpoint holds would skip the next bootstrap, which
/// is what dedups a note a peer uploaded meanwhile.
#[tokio::test]
async fn a_pending_create_no_checkpoint_holds_is_dropped() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("new.md"), "new").unwrap();
    let server = MutationServer::new();
    let mut connected = connected();
    connected.base_url = server.base_url.clone();
    connected.max_version = 1;
    connected.pull_cursor = 1;
    let state = Arc::new(Mutex::new(Some(connected)));
    let refuse = |_: &Path, _: &mut ConnectedState| Err("disk full".to_owned());

    let _ = cycle_with(&state, &root.0, &refuse).await;

    let held = state.lock().await.clone().unwrap();
    assert!(held.pending_creates.is_empty());
}

/// Progress whose save failed (here a mapping the checkpoint lacks) would pass
/// every check against a backup restored with that checkpoint, and read the
/// backup's missing notes as deletes: the session drops it after the cycle.
#[tokio::test]
async fn progress_no_checkpoint_holds_is_dropped_after_the_cycle() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    std::fs::write(root.0.join("peer.md"), "peer").unwrap();
    state
        .lock()
        .await
        .as_mut()
        .unwrap()
        .object_map
        .insert("peer.md".into(), mapped("peer-object", "peer"));
    futo_notes_core::files::vault_fs::refuse_writes_in(&root.0);

    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;
    futo_notes_core::files::vault_fs::allow_writes_in(&root.0);

    let held = state.lock().await.clone().unwrap();
    assert!(!held.object_map.contains_key("peer.md"));
    assert!(held.object_map.contains_key("a.md"));
}

#[test]
fn only_a_reload_of_the_same_checkpoint_keeps_what_the_server_refused_as_too_large() {
    let root = TempRoot::new();
    let mut held = connected();
    held.oversize_skip.insert("big.md".into(), 42);

    let same = crate::session::connect::reload_folder_checkpoint(&root.0, held.clone());
    std::fs::write(checkpoint::state_path(&root.0), "another vault").unwrap();
    let other = crate::session::connect::reload_folder_checkpoint(&root.0, held);

    assert_eq!(same.oversize_skip.get("big.md"), Some(&42));
    assert!(other.oversize_skip.is_empty());
}
