//! Going to the background stops live sync gracefully (`stop_live_and_wait`).
//! A cycle already under way finishes and keeps the version the server gave
//! its upload, so the phone's next edit is not merged against its own upload.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futo_notes_sync::{SyncSession, SyncSessionListener, SyncSummary};

use super::held_reply_proxy::proxy;
use super::*;

#[derive(Default)]
struct Counts {
    connected: u32,
    synced: u32,
    errors: Vec<String>,
}

struct Recorder(Arc<Mutex<Counts>>);

impl SyncSessionListener for Recorder {
    fn on_synced(&self, _summary: SyncSummary) {
        self.0.lock().unwrap().synced += 1;
    }
    fn on_connected(&self) {
        self.0.lock().unwrap().connected += 1;
    }
    fn on_error(&self, message: String) {
        self.0.lock().unwrap().errors.push(message);
    }
    fn on_stopped(&self) {}
}

/// What a fresh device downloads for `file`.
async fn server_text(server: &str, file: &str) -> String {
    let (fresh, vault) = fresh_client(server).await;
    let _ = pull(&fresh, &vault).await;
    let text = std::fs::read_to_string(vault.join(file)).unwrap_or_default();
    common::cleanup(&vault);
    text
}

/// The phone's own path: live sync, an edit whose upload the server commits
/// while its reply is held, then the graceful stop. The stop lets that cycle
/// finish, and the next edit of the same lines syncs as the phone's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_graceful_stop_mid_upload_lets_the_cycle_finish() {
    if common::skip_if_no_server("a_graceful_stop_mid_upload_lets_the_cycle_finish") {
        return;
    }
    let server = common::server_url().unwrap();
    let file = format!("{}.md", common::unique("bg-graceful"));
    let proxy = proxy(&server).await;
    let vault = common::temp_vault();
    let session = SyncSession::new();
    session
        .connect(&vault, &proxy.uri, common::TEST_PASSWORD)
        .await
        .expect("connect");
    std::fs::write(vault.join(&file), "L1\nL2\nL3\n").unwrap();
    session
        .sync(&vault, &no_progress, &no_pre_write)
        .await
        .expect("first sync");
    let counts = Arc::new(Mutex::new(Counts::default()));
    session
        .start_live(
            vault.clone(),
            Arc::new(Recorder(counts.clone())),
            Arc::new(no_pre_write),
        )
        .await
        .expect("start live");
    for _ in 0..150 {
        if counts.lock().unwrap().synced >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        counts.lock().unwrap().connected >= 1,
        "live sync never connected; errors={:?}",
        counts.lock().unwrap().errors
    );

    proxy.hold_next_put();
    std::fs::write(vault.join(&file), "L1\nL2 typed\nL3\n").unwrap();
    session.note_changed();
    proxy.held().await;
    let stop = tokio::spawn(session.stop_live_and_wait());
    proxy.release();
    stop.await.unwrap();

    std::fs::write(vault.join(&file), "L1\nL2 typed on\nL3\n").unwrap();
    let summary = session
        .sync(&vault, &no_progress, &no_pre_write)
        .await
        .expect("next sync");
    assert_eq!(summary.conflicts, 0, "summary = {summary:?}");
    assert!(conflict_copies_of(&vault, &file).is_empty());
    assert_eq!(
        std::fs::read_to_string(vault.join(&file)).unwrap(),
        "L1\nL2 typed on\nL3\n"
    );
    assert_eq!(server_text(&server, &file).await, "L1\nL2 typed on\nL3\n");
    common::cleanup(&vault);
}
