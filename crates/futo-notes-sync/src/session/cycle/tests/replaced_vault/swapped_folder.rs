use super::*;

#[tokio::test]
async fn a_vault_folder_replaced_by_an_empty_one_deletes_nothing_on_the_server() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    std::fs::write(root.0.join("b.md"), "beta").unwrap();
    let server = MutationServer::new();
    let state = session_on(
        &server,
        &[("a.md", "object-a", "alpha"), ("b.md", "object-b", "beta")],
    );
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();

    empty_folder(&root.0);
    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;

    assert_eq!(deletes(&server), Vec::<String>::new());
}

#[tokio::test]
async fn a_vault_folder_restored_from_an_older_backup_keeps_notes_made_since() {
    let root = TempRoot::new();
    let backup = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    copy_folder(&root.0, &backup.0);
    std::fs::write(root.0.join("b.md"), "made after the backup").unwrap();
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    assert_eq!(server.posts.load(Ordering::Relaxed), 1);

    std::fs::remove_dir_all(&root.0).unwrap();
    copy_folder(&backup.0, &root.0);
    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;

    assert_eq!(deletes(&server), Vec::<String>::new());
}

#[tokio::test]
async fn a_vault_folder_swapped_mid_push_is_reloaded_and_the_sync_still_finishes() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    std::fs::write(root.0.join("new.md"), "new").unwrap();

    cycle_with(&state, &root.0, &on_first_save(empty_folder))
        .await
        .unwrap();

    assert_eq!(deletes(&server), Vec::<String>::new());
    assert_eq!(server.posts.load(Ordering::Relaxed), 0);
    assert!(state.lock().await.as_ref().unwrap().object_map.is_empty());
}

/// Only the checkpoint is gone (a hidden-file cleaner, `git clean`): the
/// session cannot tell that from a swapped folder, so it re-learns every note
/// from the server, which deletes and uploads nothing.
#[tokio::test]
async fn a_checkpoint_deleted_on_its_own_is_relearned_without_deletes_or_uploads() {
    let root = TempRoot::new();
    let (server, state) = remote_note_session(&root.0);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();

    std::fs::remove_file(checkpoint::state_path(&root.0)).unwrap();
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();

    assert_eq!(deletes(&server), Vec::<String>::new());
    assert_eq!(server.posts.load(Ordering::Relaxed), 0);
    let relearned = state.lock().await.clone().unwrap();
    assert_eq!(relearned.object_map["a.md"].object_id, "remote-object");
    let notes: Vec<_> = std::fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".md"))
        .collect();
    assert_eq!(notes, ["a.md"]);
}

/// A cycle with nothing to send meets the swap only at its checkpoint saves,
/// which keep going and report a failure. The session reruns instead, so the
/// emptied folder fills back up within the same sync and nothing is reported.
#[tokio::test]
async fn a_vault_folder_swapped_during_an_idle_cycle_is_refilled_in_the_same_sync() {
    let root = TempRoot::new();
    let (server, state) = remote_note_session(&root.0);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();

    let summary = cycle_with(&state, &root.0, &on_first_save(empty_folder))
        .await
        .unwrap();

    assert!(summary.failures.is_empty(), "{:?}", summary.failures);
    assert_eq!(deletes(&server), Vec::<String>::new());
    assert_eq!(
        std::fs::read_to_string(root.0.join("a.md")).unwrap(),
        "alpha"
    );
}

#[tokio::test]
async fn a_vault_folder_swapped_again_during_the_rerun_says_so() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    let swaps = AtomicU32::new(0);
    let swap_every_save = move |root: &Path, state: &mut ConnectedState| {
        let swap = swaps.fetch_add(1, Ordering::Relaxed);
        std::fs::write(
            checkpoint::state_path(root),
            format!("another vault {swap}"),
        )
        .unwrap();
        checkpoint::save(root, state)
    };

    let error = cycle_with(&state, &root.0, &swap_every_save)
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Your notes folder changed while syncing. Sync again."
    );
    assert_eq!(deletes(&server), Vec::<String>::new());
}

/// A backup can hold a pre-port `.app-state.json` and no newer checkpoint. Its
/// map is long stale; reloading it would turn every note it lists that the
/// backup lacks into a remote delete.
#[tokio::test]
async fn a_swapped_in_folder_never_revives_a_pre_port_object_map() {
    let root = TempRoot::new();
    let (server, state) = remote_note_session(&root.0);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    let collection_id = state.lock().await.as_ref().unwrap().collection_id.clone();

    empty_folder(&root.0);
    std::fs::write(
        root.0.join(".app-state.json"),
        format!(
            r#"{{"e2eeCollectionId":"{collection_id}","e2eeMaxVersion":2,"e2eeObjectMap":{{"a.md":{{"objectId":"remote-object","version":1,"blobKey":"remote-blob"}}}}}}"#
        ),
    )
    .unwrap();
    let _ = cycle_with(&state, &root.0, &checkpoint::save).await;

    assert_eq!(deletes(&server), Vec::<String>::new());
}

/// The swapped attempt had already written a peer's note, and the reloaded map
/// holds it, so the rerun has nothing to report: the app hears of it from the
/// first attempt.
#[tokio::test]
async fn what_a_swapped_attempt_did_to_notes_is_still_reported_after_the_rerun() {
    let root = TempRoot::new();
    let mut connected = connected();
    let server = MutationServer::with_remote_note(&connected.vault_key, "a.md", "alpha");
    connected.base_url = server.base_url.clone();
    let state = Arc::new(Mutex::new(Some(connected)));
    let rewritten = AtomicBool::new(false);
    let save_then_rewrite = move |root: &Path, state: &mut ConnectedState| {
        let saved = checkpoint::save(root, state);
        if !state.object_map.is_empty() && !rewritten.swap(true, Ordering::Relaxed) {
            let path = checkpoint::state_path(root);
            let same_map = format!("{}\n", std::fs::read_to_string(&path).unwrap());
            std::fs::write(path, same_map).unwrap();
        }
        saved
    };

    let summary = cycle_with(&state, &root.0, &save_then_rewrite)
        .await
        .unwrap();

    assert!(summary.failures.is_empty(), "{:?}", summary.failures);
    assert_eq!(summary.peer_updated_ids.len(), 1, "{summary:?}");
    assert_eq!(summary.downloaded, 1, "{summary:?}");
}

/// The push met the swap only as a refused save; a pull on the old map could
/// still move or overwrite the new folder's notes, so the attempt ends there.
#[tokio::test]
async fn a_swap_met_by_the_push_ends_the_attempt_before_the_pull() {
    let root = TempRoot::new();
    std::fs::write(root.0.join("a.md"), "alpha").unwrap();
    let server = MutationServer::new();
    let state = session_on(&server, &[("a.md", "object-a", "alpha")]);
    cycle_with(&state, &root.0, &checkpoint::save)
        .await
        .unwrap();
    let listed_before = object_listings(&server);
    let swap = on_first_save(|root| {
        std::fs::write(checkpoint::state_path(root), "another vault").unwrap()
    });

    cycle_with(&state, &root.0, &swap).await.unwrap();

    let rerun_bootstrap_and_pull = 2;
    assert_eq!(
        object_listings(&server) - listed_before,
        rerun_bootstrap_and_pull
    );
}
