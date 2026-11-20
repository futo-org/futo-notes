//! Production-readiness suite: drives the FULL sync-server API through the real
//! native Rust `SyncSession` path against a live server,
//! plus raw-HTTP checks for endpoints the native client doesn't wrap and the
//! error contract.
//!
//! Gated on `FUTO_TEST_SERVER` (a DEV-mode server). The hosted scenarios run
//! against the stub (`hosted_setup.rs`) and the hosted test stack
//! (`hosted_stack.rs`), not here. Run single-threaded (shared dev vault):
//!
//!   node tests/sync-integration.mjs        # starts both servers, runs both families
//!
//! or by hand against a server you already have:
//!   FUTO_TEST_SERVER=http://127.0.0.1:3005 \
//!     cargo test -p futo-notes-sync --test server_integration -- --ignored --test-threads=1

mod common;
// Only for its test HTTP client: the hosted scenarios run elsewhere.
#[allow(dead_code, unused_imports)]
mod hosted_scenarios;

use std::path::Path;
use std::path::PathBuf;

use futo_notes_sync::ConnectedState;
use futo_notes_sync::SyncProgress;

/// No-op sync hooks (no progress UI, no watcher to suppress in the test).
fn no_progress(_p: SyncProgress) {}
fn no_pre_write(_f: &str) {}

/// Connect a fresh throwaway client (its own empty vault).
async fn fresh_client(server: &str) -> (ConnectedState, PathBuf) {
    let vault = common::temp_vault();
    let (state, _info) = futo_notes_sync::connect(&vault, server, common::TEST_PASSWORD)
        .await
        .expect("connect");
    (state, vault)
}

async fn pull(state: &ConnectedState, vault: &Path) -> ConnectedState {
    futo_notes_sync::run_pull(state, vault, state.pull_cursor, &no_progress, &no_pre_write)
        .await
        .expect("pull")
        .1
}

async fn dev_login(server: &str) -> String {
    let client = crate::hosted_scenarios::test_http();
    let res = client
        .post(format!("{server}/api/auth/dev/login"))
        .json(&serde_json::json!({"email":"local@futo-notes.local","name":"FUTO Notes"}))
        .send()
        .await
        .expect("dev login");
    let v: serde_json::Value = res.json().await.expect("login json");
    v["token"].as_str().expect("token").to_owned()
}

async fn create_collection_raw(server: &str, token: &str) -> String {
    let res = crate::hosted_scenarios::test_http()
        .post(format!("{server}/api/collections"))
        .bearer_auth(token)
        .send()
        .await
        .expect("create collection");
    let v: serde_json::Value = res.json().await.expect("collection json");
    v["collection"]["id"]
        .as_str()
        .expect("collection id")
        .to_owned()
}

async fn post_blob_object_raw(server: &str, token: &str, cid: &str, body: &[u8]) {
    let res = crate::hosted_scenarios::test_http()
        .post(format!("{server}/api/collections/{cid}/blob-objects"))
        .bearer_auth(token)
        .header("content-type", "application/octet-stream")
        .body(body.to_vec())
        .send()
        .await
        .expect("post blob object");
    assert!(
        res.status().is_success(),
        "post blob-object failed: {}",
        res.status()
    );
}

/// Delete every collection the token's user owns (test cleanup so a keyless or
/// stale vault doesn't leak into the shared singleton dev user's next test).
async fn delete_all_collections_raw(server: &str, token: &str) {
    let http = crate::hosted_scenarios::test_http();
    let res = http
        .get(format!("{server}/api/collections"))
        .bearer_auth(token)
        .send()
        .await
        .expect("list collections");
    let v: serde_json::Value = res.json().await.expect("collections json");
    if let Some(arr) = v["collections"].as_array() {
        for c in arr {
            if let Some(id) = c["id"].as_str() {
                let _ = http
                    .delete(format!("{server}/api/collections/{id}"))
                    .bearer_auth(token)
                    .send()
                    .await;
            }
        }
    }
}

#[path = "server_integration/background_stop.rs"]
mod background_stop;
#[path = "server_integration/connect.rs"]
mod connect;
#[path = "server_integration/held_reply_proxy.rs"]
mod held_reply_proxy;
#[path = "server_integration/folder_sync/mod.rs"]
mod folder_sync;
#[path = "server_integration/name_collisions.rs"]
mod name_collisions;
#[path = "server_integration/oversize_blob.rs"]
mod oversize_blob;
#[path = "server_integration/pairing.rs"]
mod pairing;
#[path = "server_integration/perf.rs"]
mod perf;
#[path = "server_integration/push_first.rs"]
mod push_first;
#[path = "server_integration/raw_http.rs"]
mod raw_http;
#[path = "server_integration/reconnect.rs"]
mod reconnect;
#[path = "server_integration/rename_identity.rs"]
mod rename_identity;
#[path = "server_integration/round_trip.rs"]
mod round_trip;

/// Conflict copies minted for `file` ("name.md" → "name (conflict …).md")
/// present in `vault`. Scoped to the file's own stem because the integration
/// server's collection is shared across tests.
fn conflict_copies_of(vault: &Path, file: &str) -> Vec<String> {
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let prefix = format!("{stem} (conflict");
    std::fs::read_dir(vault)
        .expect("read vault dir")
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with(&prefix))
        .collect()
}
