//! Syncing through the regional hosted service: blobs in the account's
//! region, storage tokens that rotate, receipts, and the account states that
//! stop sync. The `stub_` scenarios steer the stub into failures a real
//! server only meets by accident (`POST /stub/faults`), so they run against
//! the stub alone.

use std::path::PathBuf;

use futo_notes_sync::{SyncErrorKind, SyncSessionListener, SyncSummary};

use super::*;

/// A device signed in, holding the vault key, and connected to sync.
pub(crate) struct Connected {
    pub(crate) secrets: Arc<DeviceSecrets>,
    pub(crate) setup: Arc<HostedSetup>,
    pub(crate) sync: SyncSession,
    pub(crate) root: PathBuf,
}

impl Connected {
    pub(crate) async fn sync(&self) -> Result<SyncSummary, SyncErrorKind> {
        self.sync.sync(&self.root, &|_| {}, &|_| {}).await
    }

    pub(crate) fn write(&self, name: &str, content: &str) {
        std::fs::write(self.root.join(name), content).expect("write a note");
    }

    pub(crate) fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(name)).ok()
    }
}

impl Drop for Connected {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The first device: creates the vault and connects. On a server that sells
/// subscriptions the account is put in the no-vault, entitled shape first; the
/// real stack sells nothing and every scenario there is a new account.
pub(crate) async fn first_device(base: &str) -> Connected {
    let secrets = DeviceSecrets::new();
    let setup = device_signed_in(base, &secrets).await;
    if probe_sign_in_flow(base).await.expect("probe")
        == (SignInFlow::Hosted {
            sells_subscriptions: true,
        })
    {
        without_a_vault(&setup).await;
        entitled(&setup).await;
    }
    setup
        .create_vault(VAULT_PASSWORD)
        .await
        .expect("create the vault");
    connect(setup, secrets).await
}

/// Another device on the same account: unlocks with the vault password.
pub(crate) async fn second_device(base: &str) -> Connected {
    let secrets = DeviceSecrets::new();
    let setup = device_signed_in(base, &secrets).await;
    setup
        .unlock_with_vault_password(VAULT_PASSWORD)
        .await
        .expect("unlock");
    connect(setup, secrets).await
}

async fn connect(setup: Arc<HostedSetup>, secrets: Arc<DeviceSecrets>) -> Connected {
    let root = fresh_vault();
    let sync = SyncSession::new();
    setup
        .connect_sync(&sync, &root)
        .await
        .expect("connect sync");
    Connected {
        secrets,
        setup,
        sync,
        root,
    }
}

async fn stub_faults(base: &str, faults: serde_json::Value) {
    let response = test_http()
        .post(format!("{base}/stub/faults"))
        .json(&faults)
        .send()
        .await
        .expect("set stub faults");
    assert!(response.status().is_success());
}

async fn stub_inspect(base: &str) -> serde_json::Value {
    test_http()
        .get(format!("{base}/stub/inspect"))
        .send()
        .await
        .expect("inspect the stub")
        .json()
        .await
        .expect("stub state")
}

/// A note written on one device reaches another through the region, and both
/// devices keep the refresh token the exchange rotated to.
pub async fn a_note_round_trips_through_the_region(base: &str) {
    let phone = first_device(base).await;
    let minted = phone.secrets.held_storage_refresh();
    phone.write("grocery list.md", "eggs\nflour\n");
    let pushed = phone.sync().await.expect("phone sync");
    assert_eq!(pushed.uploaded, 1, "{pushed:?}");
    assert!(pushed.failures.is_empty(), "{:?}", pushed.failures);

    let rotated = phone.secrets.held_storage_refresh();
    assert!(rotated.is_some(), "the refresh token was lost");
    assert_ne!(rotated, minted, "the exchange's replacement was not kept");
    assert!(
        phone.secrets.held_region_endpoint().is_some(),
        "the region endpoint was not kept beside the token"
    );

    let laptop = second_device(base).await;
    let pulled = laptop.sync().await.expect("laptop sync");
    assert!(pulled.failures.is_empty(), "{:?}", pulled.failures);
    assert_eq!(
        laptop.read("grocery list.md").as_deref(),
        Some("eggs\nflour\n")
    );

    // An edit travels back the other way, as an update claimed by receipt.
    laptop.write("grocery list.md", "eggs\nflour\nmilk\n");
    let edited = laptop.sync().await.expect("laptop pushes the edit");
    assert_eq!(edited.uploaded, 1, "{edited:?}");
    phone.sync().await.expect("phone pulls the edit");
    assert_eq!(
        phone.read("grocery list.md").as_deref(),
        Some("eggs\nflour\nmilk\n")
    );
}

/// The exchange commits and its answer is lost: the device presents the same
/// token again, gets the same replacement, and stays signed in.
pub async fn stub_a_lost_token_answer_keeps_the_device_signed_in(base: &str) {
    let phone = first_device(base).await;
    stub_faults(base, serde_json::json!({ "lose_exchange_answers": 1 })).await;
    phone.write("note.md", "hello");
    let summary = phone.sync().await.expect("sync through a lost answer");
    assert_eq!(summary.uploaded, 1);
    let minted = phone
        .secrets
        .everything_written()
        .into_iter()
        .find(|written| written.starts_with("refresh-"))
        .expect("the minted refresh token");
    assert_eq!(
        phone.secrets.held_storage_refresh(),
        Some(format!("{minted}'")),
        "the device kept something other than the one replacement"
    );
    assert_eq!(stub_inspect(base).await["exchanges"], 2);
}

/// Storage refuses the access token: one renewal, then the write lands.
pub async fn stub_an_expired_access_token_is_renewed_once(base: &str) {
    let phone = first_device(base).await;
    phone.write("one.md", "1");
    phone.sync().await.expect("first sync");
    stub_faults(base, serde_json::json!({ "expire_access_tokens": true })).await;
    phone.write("two.md", "2");
    let summary = phone.sync().await.expect("sync after expiry");
    assert_eq!(summary.uploaded, 1);
    assert!(summary.failures.is_empty(), "{:?}", summary.failures);
    assert_eq!(stub_inspect(base).await["exchanges"], 2);
}

/// A device holding a token the chain has moved past (a restored backup, or
/// a second install sharing one token) is reuse: the server signs the session
/// out, and the device is told to sign in — keeping its vault key, its
/// checkpoint and every note.
pub async fn stub_a_reused_refresh_token_signs_in_again_and_keeps_the_vault(base: &str) {
    let phone = first_device(base).await;
    let minted = phone.secrets.held_storage_refresh().expect("minted");
    phone.write("one.md", "1");
    phone.sync().await.expect("first sync rotates once");
    stub_faults(base, serde_json::json!({ "expire_access_tokens": true })).await;
    phone.write("two.md", "2");
    phone.sync().await.expect("second sync rotates again");

    phone.secrets.hold_storage_refresh(&minted);
    let restored = SyncSession::new();
    phone
        .setup
        .connect_sync(&restored, &phone.root)
        .await
        .expect("connect");
    phone.write("three.md", "3");
    let error = restored
        .sync(&phone.root, &|_| {}, &|_| {})
        .await
        .unwrap_err();

    assert!(matches!(error, SyncErrorKind::SessionRevoked), "{error:?}");
    assert_eq!(phone.secrets.held_storage_refresh(), None);
    assert!(
        phone.secrets.held_vault_key().is_some(),
        "the vault key went"
    );
    assert!(
        phone.root.join(".e2ee-state.json").exists(),
        "the checkpoint went"
    );
    assert_eq!(phone.read("one.md").as_deref(), Some("1"));
    assert!(
        !phone.setup.has_saved_vault().await.expect("read"),
        "a revoked device would resume instead of signing in"
    );
}

/// `receipt_used`: a fresh upload under a fresh Mutation-Id, and one note.
pub async fn stub_a_spent_receipt_lands_the_note_once(base: &str) {
    let phone = first_device(base).await;
    stub_faults(base, serde_json::json!({ "receipt_used": 1 })).await;
    phone.write("note.md", "hello");
    let summary = phone.sync().await.expect("sync");
    assert_eq!(summary.uploaded, 1);
    let state = stub_inspect(base).await;
    let claims = state["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 2);
    assert_ne!(claims[0], claims[1], "retried under the spent Mutation-Id");
    assert_eq!(state["objects"], 1);
}

/// A create whose answer is lost leaves the note's Mutation-Id where it was.
/// Whether the pull adopts the committed object first or the next push
/// replays the id, the note exists once and no second id is ever sent.
pub async fn stub_a_lost_create_answer_lands_the_note_once(base: &str) {
    let phone = first_device(base).await;
    stub_faults(base, serde_json::json!({ "lose_create_answers": 1 })).await;
    phone.write("note.md", "hello");
    let first = phone.sync().await.expect("first sync");
    assert_eq!(first.uploaded, 0);
    phone.sync().await.expect("second sync");
    phone.sync().await.expect("third sync");

    let state = stub_inspect(base).await;
    let claims = state["claims"].as_array().unwrap();
    assert!(
        claims.iter().all(|claim| claim == &claims[0]),
        "a lost answer moved the note to a second Mutation-Id: {claims:?}"
    );
    assert_eq!(state["objects"], 1);
    assert_eq!(phone.read("note.md").as_deref(), Some("hello"));
}

/// No region yet: there is nowhere to put a note, and sync says exactly that.
pub async fn stub_no_region_is_its_own_error(base: &str) {
    let minted: Minted = test_http()
        .post(format!("{base}/stub/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let secrets = DeviceSecrets::new();
    let setup = device(base, &secrets);
    setup
        .adopt_session(&minted.token, &minted.storage_refresh_token)
        .await
        .unwrap();
    without_a_vault(&setup).await;
    entitled(&setup).await;
    setup.create_vault(VAULT_PASSWORD).await.unwrap();
    let phone = connect(setup, secrets).await;
    phone.write("note.md", "hello");
    let error = phone.sync().await.unwrap_err();
    assert!(matches!(error, SyncErrorKind::NoRegion), "{error:?}");
}

/// Records whether live sync stopped on its own.
struct StopWatch(tokio::sync::mpsc::UnboundedSender<String>);

impl SyncSessionListener for StopWatch {
    fn on_synced(&self, _: SyncSummary) {}
    fn on_connected(&self) {}
    fn on_error(&self, message: String) {
        let _ = self.0.send(format!("error: {message}"));
    }
    fn on_stopped(&self) {
        let _ = self.0.send("stopped".into());
    }
}

/// A pending deletion closes every sync route: a cycle names it with the date
/// the purge may begin, live sync stops instead of reconnecting, and restoring
/// the account opens sync again.
pub async fn a_pending_deletion_stops_sync_until_restored(base: &str) {
    let phone = first_device(base).await;
    phone.write("note.md", "hello");
    phone.sync().await.expect("sync before deletion");

    let deleted = as_account(&phone.setup, reqwest::Method::DELETE, "/api/account").await;
    assert!(
        deleted.status().is_success(),
        "delete: {}",
        deleted.status()
    );

    match phone.sync().await.unwrap_err() {
        SyncErrorKind::AccountPendingDeletion { purge_at } => {
            assert!(purge_at.is_some(), "the purge date was not read")
        }
        other => panic!("expected a pending deletion, got {other:?}"),
    }

    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    phone
        .sync
        .start_live(
            phone.root.clone(),
            Arc::new(StopWatch(events)),
            Arc::new(|_: &str| {}),
        )
        .await
        .expect("start live");
    let stopped = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(event) = received.recv().await {
            if event == "stopped" {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(
        stopped,
        "live sync kept reconnecting into a pending deletion"
    );

    let restored = as_account(&phone.setup, reqwest::Method::POST, "/api/account/restore").await;
    assert!(restored.status().is_success());
    phone.write("after.md", "back");
    let summary = phone.sync().await.expect("sync after restore");
    assert_eq!(summary.uploaded, 1);
}
