use super::*;

pub(super) fn mapped(object_id: &str, content: &str) -> crate::checkpoint::ObjectState {
    crate::checkpoint::ObjectState {
        object_id: object_id.into(),
        version: 1,
        blob_key: format!("{object_id}-blob"),
        hash: Some(futo_notes_core::hash::hash_sha256(content)),
        mtime_ms: None,
        size_bytes: None,
    }
}

pub(super) fn session_on(
    server: &MutationServer,
    notes: &[(&str, &str, &str)],
) -> Arc<Mutex<Option<ConnectedState>>> {
    let mut connected = connected();
    connected.base_url = server.base_url.clone();
    connected.max_version = 1;
    connected.pull_cursor = 1;
    for (name, object_id, content) in notes {
        connected
            .object_map
            .insert((*name).into(), mapped(object_id, content));
    }
    Arc::new(Mutex::new(Some(connected)))
}

pub(super) async fn cycle_with(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    root: &Path,
    save_checkpoint: &SaveCheckpoint,
) -> Result<SyncSummary, SyncErrorKind> {
    run_with_checkpoint(
        state,
        &Arc::new(Mutex::new(())),
        root,
        &|_: crate::sync::SyncProgress| {},
        &|_: &str| {},
        save_checkpoint,
        &SyncRunJournal::disabled(),
    )
    .await
}

pub(super) fn deletes(server: &MutationServer) -> Vec<String> {
    server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.starts_with("DELETE "))
        .cloned()
        .collect()
}

pub(super) fn object_listings(server: &MutationServer) -> usize {
    server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.starts_with("GET ") && request.contains("/objects"))
        .count()
}

pub(super) fn remote_note_session(
    root: &Path,
) -> (MutationServer, Arc<Mutex<Option<ConnectedState>>>) {
    std::fs::write(root.join("a.md"), "alpha").unwrap();
    let mut connected = connected();
    let server = MutationServer::with_remote_note(&connected.vault_key, "a.md", "alpha");
    connected.base_url = server.base_url.clone();
    connected.max_version = 2;
    connected.pull_cursor = 2;
    connected.object_map.insert(
        "a.md".into(),
        crate::checkpoint::ObjectState {
            blob_key: "remote-blob".into(),
            ..mapped("remote-object", "alpha")
        },
    );
    (server, Arc::new(Mutex::new(Some(connected))))
}

pub(super) fn empty_folder(root: &Path) {
    std::fs::remove_dir_all(root).unwrap();
    std::fs::create_dir(root).unwrap();
}

pub(super) fn on_first_save(
    change: impl Fn(&Path) + Send + Sync + 'static,
) -> impl Fn(&Path, &mut ConnectedState) -> Result<(), String> + Send + Sync + 'static {
    let changed = AtomicBool::new(false);
    move |root, state| {
        if !changed.swap(true, Ordering::Relaxed) {
            change(root);
        }
        checkpoint::save(root, state)
    }
}

pub(super) fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}
