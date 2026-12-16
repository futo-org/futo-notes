//! A shell's root guard is asked before every cycle reads or writes the folder,
//! so a folder that changed hands after the session started is never synced.

use super::*;
use crate::sync::RootGuard;
use futo_notes_core::files::folder_owner::{check_folder, OWNER_MARKER_FILE};

const DEV: &str = "com.futo.notes.dev";
const PROD: &str = "com.futo.notes";

/// The development build's rule, as a shell installs it.
fn dev_guard() -> Arc<RootGuard> {
    Arc::new(|root: &Path| {
        check_folder(DEV, root, false).map_err(|refusal| format!("refused: {}", refusal.reason()))
    })
}

async fn cycle_guarded(
    state: &Arc<Mutex<Option<ConnectedState>>>,
    root: &Path,
    guard: &Arc<RootGuard>,
) -> Result<SyncSummary, SyncErrorKind> {
    let clients = HttpClients::new().unwrap();
    run_with_checkpoint_and_clients(
        state,
        &Arc::new(Mutex::new(())),
        root,
        &|_: crate::sync::SyncProgress| {},
        &|_: &str| {},
        &checkpoint::save,
        &SyncRunJournal::disabled(),
        &clients,
        Some(guard),
    )
    .await
}

fn files_in(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The live engine keeps the root it started with. After a production install's
/// folder takes that path, a cycle sends nothing and writes nothing, and the
/// refusal reaches the caller as a refusal, not as a network or disk error.
#[tokio::test]
async fn a_cycle_on_a_root_that_became_production_marked_sends_and_writes_nothing() {
    let root = TempRoot::new();
    let server = MutationServer::new();
    let mut held = connected();
    held.base_url = server.base_url.clone();
    let state = Arc::new(Mutex::new(Some(held)));
    let guard = dev_guard();

    std::fs::write(root.0.join("mine.md"), "first").unwrap();
    let summary = cycle_guarded(&state, &root.0, &guard).await.unwrap();
    assert_eq!(summary.uploaded, 1);
    assert_eq!(server.posts.load(Ordering::Relaxed), 1);

    // The folder is replaced by a production install's, holding its own notes.
    std::fs::write(root.0.join(OWNER_MARKER_FILE), format!("{PROD}\n")).unwrap();
    std::fs::write(root.0.join("theirs.md"), "production note").unwrap();
    std::fs::write(root.0.join("mine.md"), "edited since").unwrap();
    let before = files_in(&root.0);
    let requests_before = server.requests.lock().unwrap().len();
    let checkpoint_before = std::fs::read(root.0.join(".e2ee-state.json")).ok();
    assert!(
        checkpoint_before.is_some(),
        "the first cycle saved no sync state"
    );

    let refused = cycle_guarded(&state, &root.0, &guard).await.unwrap_err();

    assert!(
        matches!(&refused, SyncErrorKind::FolderRefused(message) if message.starts_with("refused:")),
        "{refused:?}"
    );
    assert_eq!(
        server.posts.load(Ordering::Relaxed),
        1,
        "something was uploaded"
    );
    assert_eq!(
        server.requests.lock().unwrap().len(),
        requests_before,
        "the cycle talked to the server"
    );
    assert_eq!(files_in(&root.0), before, "the cycle wrote into the folder");
    assert_eq!(
        std::fs::read(root.0.join(".e2ee-state.json")).ok(),
        checkpoint_before,
        "the cycle rewrote the sync state"
    );
    assert_eq!(
        std::fs::read_to_string(root.0.join("theirs.md")).unwrap(),
        "production note"
    );
}

/// No guard is a shell that vetoes nothing (the CLI, a production build): the
/// same folder syncs.
#[tokio::test]
async fn without_a_guard_a_production_marked_root_still_syncs() {
    let root = TempRoot::new();
    let server = MutationServer::new();
    let mut held = connected();
    held.base_url = server.base_url.clone();
    let state = Arc::new(Mutex::new(Some(held)));
    std::fs::write(root.0.join(OWNER_MARKER_FILE), format!("{PROD}\n")).unwrap();
    std::fs::write(root.0.join("a.md"), "body").unwrap();

    let summary = run_with_checkpoint(
        &state,
        &Arc::new(Mutex::new(())),
        &root.0,
        &|_: crate::sync::SyncProgress| {},
        &|_: &str| {},
        &checkpoint::save,
        &SyncRunJournal::disabled(),
    )
    .await
    .unwrap();

    assert_eq!(summary.uploaded, 1);
}
