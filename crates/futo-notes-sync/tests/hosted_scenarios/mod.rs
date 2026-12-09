//! The hosted-setup scenarios, written once and run twice: against the
//! in-test stub (`tests/hosted_setup.rs`, which is what CI gets) and against
//! the hosted test stack a futo-notes-server release ships
//! (`tests/hosted_stack.rs`, gated on `HOSTED_STACK_API_URL`).
//!
//! They drive the public surface a shell would call and assert on what a
//! person would observe — which step the flow reached, whether the account may
//! write — never on HTTP call order or state-machine internals.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futo_notes_sync::{
    probe_sign_in_flow, BillingStatus, EntitlementOutcome, HostedError, HostedSetup,
    PairingOutcome, PollSchedule, RecoveryKeyToSave, SetupStep, SignInFlow, SyncSession,
    VaultSecrets,
};

mod account_lifecycle;
mod accounts;
mod legacy_vaults;
mod new_recovery_key;
mod pairing;
mod regional;
mod sign_in;
mod vault_doors;
mod wizard_lifecycle;

// `tests/hosted_stack.rs` signs each scenario in as its own account.
pub use account_lifecycle::*;
#[allow(unused_imports)]
pub use accounts::ACCOUNT;
use accounts::{browse_to_redirect, device_signed_in, sign_in_as, signed_in_device};
pub use legacy_vaults::*;
pub use new_recovery_key::*;
pub use pairing::*;
pub use regional::*;
pub use sign_in::*;
pub use vault_doors::*;
pub use wizard_lifecycle::*;

/// The entitlement wait, shrunk so a test spends milliseconds where a person
/// spends minutes. The give-up stays long enough that a slow real server is
/// not mistaken for a person who walked away.
const SCHEDULE: PollSchedule = PollSchedule {
    first: Duration::from_millis(20),
    max: Duration::from_millis(60),
    give_up_after: Duration::from_secs(20),
};

/// One device's OS secret store, in memory.
///
/// It also keeps every value ever written, which is how a test can assert
/// what a device never kept (a pairing code).
///
/// `sync_password` is the OTHER credential a real device's store can hold —
/// the self-hosted sync password — which no hosted step writes and one clears.
#[derive(Default)]
pub struct DeviceSecrets {
    vault_key: Mutex<Option<[u8; 32]>>,
    token: Mutex<Option<String>>,
    storage_refresh: Mutex<Option<String>>,
    region_endpoint: Mutex<Option<String>>,
    pending_sign_in: Mutex<Option<String>>,
    vault_account: Mutex<Option<String>>,
    sync_password: Mutex<Option<String>>,
    fresh_sign_in: Mutex<bool>,
    pending_recovery_key: Mutex<Option<String>>,
    /// Set to make the next recovery-key write the last thing this device
    /// does: the record is stored, then the call fails as a killed process
    /// would, before anything reaches the server.
    die_after_pending_write: Mutex<bool>,
    written: Mutex<Vec<String>>,
}

impl DeviceSecrets {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn held_vault_key(&self) -> Option<[u8; 32]> {
        *self.vault_key.lock().unwrap()
    }

    fn held_token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }

    fn held_storage_refresh(&self) -> Option<String> {
        self.storage_refresh.lock().unwrap().clone()
    }

    fn held_region_endpoint(&self) -> Option<String> {
        self.region_endpoint.lock().unwrap().clone()
    }

    /// What a backup restored onto another phone, or a crash between the
    /// server's rotation and the keychain write, would leave behind.
    fn hold_storage_refresh(&self, token: &str) {
        *self.storage_refresh.lock().unwrap() = Some(token.to_owned());
    }

    /// Everything this device ever wrote to its secret store.
    fn everything_written(&self) -> Vec<String> {
        self.written.lock().unwrap().clone()
    }

    /// A device that signed in but never unlocked — or one whose key was
    /// forgotten — while its saved session stays good.
    fn forget_vault_key(&self) {
        *self.vault_key.lock().unwrap() = None;
    }

    /// A device that has connected to someone's own server before, and so is
    /// still holding the sync password that reconnects to it.
    fn hold_sync_password(&self, password: &str) {
        *self.sync_password.lock().unwrap() = Some(password.to_owned());
    }

    fn held_sync_password(&self) -> Option<String> {
        self.sync_password.lock().unwrap().clone()
    }

    /// The recovery key record the engine kept to show, if any.
    fn held_pending_recovery_key(&self) -> Option<String> {
        self.pending_recovery_key.lock().unwrap().clone()
    }

    fn die_after_pending_write(&self) {
        *self.die_after_pending_write.lock().unwrap() = true;
    }

    /// What an earlier build left on a device it set up: the vault key and
    /// the account it belongs to.
    fn hold_vault_key(&self, key: [u8; 32], user_id: &str) {
        *self.vault_key.lock().unwrap() = Some(key);
        *self.vault_account.lock().unwrap() = Some(user_id.to_owned());
    }
}

impl VaultSecrets for DeviceSecrets {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        Ok(self.held_vault_key())
    }

    fn set_vault_key(&self, key: &[u8; 32]) -> Result<(), String> {
        self.written.lock().unwrap().push(hex(key));
        *self.vault_key.lock().unwrap() = Some(*key);
        Ok(())
    }

    fn delete_vault_key(&self) -> Result<(), String> {
        *self.vault_key.lock().unwrap() = None;
        Ok(())
    }

    fn session_token(&self) -> Result<Option<String>, String> {
        Ok(self.held_token())
    }

    fn set_session_token(&self, token: &str) -> Result<(), String> {
        self.written.lock().unwrap().push(token.to_owned());
        *self.token.lock().unwrap() = Some(token.to_owned());
        Ok(())
    }

    fn delete_session_token(&self) -> Result<(), String> {
        *self.token.lock().unwrap() = None;
        Ok(())
    }

    fn delete_sync_password(&self) -> Result<(), String> {
        *self.sync_password.lock().unwrap() = None;
        Ok(())
    }

    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        Ok(self.held_storage_refresh())
    }

    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        self.written.lock().unwrap().push(token.to_owned());
        *self.storage_refresh.lock().unwrap() = Some(token.to_owned());
        Ok(())
    }

    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        *self.storage_refresh.lock().unwrap() = None;
        Ok(())
    }

    fn region_endpoint(&self) -> Result<Option<String>, String> {
        Ok(self.held_region_endpoint())
    }

    fn set_region_endpoint(&self, endpoint: &str) -> Result<(), String> {
        *self.region_endpoint.lock().unwrap() = Some(endpoint.to_owned());
        Ok(())
    }

    fn delete_region_endpoint(&self) -> Result<(), String> {
        *self.region_endpoint.lock().unwrap() = None;
        Ok(())
    }

    fn pending_sign_in(&self) -> Result<Option<String>, String> {
        Ok(self.pending_sign_in.lock().unwrap().clone())
    }

    fn set_pending_sign_in(&self, pending: &str) -> Result<(), String> {
        *self.pending_sign_in.lock().unwrap() = Some(pending.to_owned());
        Ok(())
    }

    fn delete_pending_sign_in(&self) -> Result<(), String> {
        *self.pending_sign_in.lock().unwrap() = None;
        Ok(())
    }

    fn vault_account(&self) -> Result<Option<String>, String> {
        Ok(self.vault_account.lock().unwrap().clone())
    }

    fn set_vault_account(&self, user_id: &str) -> Result<(), String> {
        *self.vault_account.lock().unwrap() = Some(user_id.to_owned());
        Ok(())
    }

    fn delete_vault_account(&self) -> Result<(), String> {
        *self.vault_account.lock().unwrap() = None;
        Ok(())
    }

    fn fresh_sign_in(&self) -> Result<bool, String> {
        Ok(*self.fresh_sign_in.lock().unwrap())
    }

    fn set_fresh_sign_in(&self, due: bool) -> Result<(), String> {
        *self.fresh_sign_in.lock().unwrap() = due;
        Ok(())
    }

    fn pending_recovery_key(&self) -> Result<Option<String>, String> {
        Ok(self.held_pending_recovery_key())
    }

    fn set_pending_recovery_key(&self, pending: &str) -> Result<(), String> {
        self.written.lock().unwrap().push(pending.to_owned());
        *self.pending_recovery_key.lock().unwrap() = Some(pending.to_owned());
        if std::mem::take(&mut *self.die_after_pending_write.lock().unwrap()) {
            return Err("the app was killed".into());
        }
        Ok(())
    }

    fn delete_pending_recovery_key(&self) -> Result<(), String> {
        *self.pending_recovery_key.lock().unwrap() = None;
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A device: a setup over its own secret store. Two of these against one
/// server are two devices on one account, which is the whole of the
/// "vault exists" shape.
fn device(base: &str, secrets: &Arc<DeviceSecrets>) -> Arc<HostedSetup> {
    Arc::new(
        HostedSetup::at(base)
            .expect("hosted setup")
            .with_entitlement_schedule(SCHEDULE)
            .with_secrets(Arc::clone(secrets) as Arc<dyn VaultSecrets>),
    )
}

/// What reopening the app amounts to: a brand-new setup, holding nothing but
/// the same device's secret store. Every step it lands on is derived, because
/// there is nothing else left to derive it from.
fn reopened(base: &str, secrets: &Arc<DeviceSecrets>) -> Arc<HostedSetup> {
    device(base, secrets)
}

/// The OTHER credential — what a device that once connected to someone's own
/// server is still holding. Nothing hosted ever writes it; one hosted step
/// clears it.
const A_SELF_HOSTED_PASSWORD: &str = "the password for my own server";

/// A test client builder. reqwest is built without a crypto provider of its own
/// (`rustls-no-provider`), so building without a preconfigured TLS config would
/// panic; these clients only speak http:// to local servers, and any https://
/// they meet is checked against the bundled Mozilla roots.
pub(crate) fn test_http_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().tls_backend_preconfigured(
        futo_notes_sync::bundled_roots_client_config().expect("test TLS config"),
    )
}

pub(crate) fn test_http() -> reqwest::Client {
    test_http_builder().build().expect("test HTTP client")
}

/// A signed-in device on this scenario's account, region chosen.
async fn signed_in(base: &str) -> Arc<HostedSetup> {
    device_signed_in(base, &DeviceSecrets::new()).await
}

/// Lapses the subscription through the `/dev` panel's billing events, which
/// the real stack serves and the stub mirrors, then reads billing again.
async fn lapse(setup: &HostedSetup) -> BillingStatus {
    let response = as_account(setup, reqwest::Method::POST, "/dev/billing/events/lapse").await;
    assert!(
        response.status().is_success(),
        "lapse: {}",
        response.status()
    );
    setup.billing_status().await.expect("billing status")
}

/// The key the save screen shows. Panics when there is none.
async fn to_save(setup: &HostedSetup) -> RecoveryKeyToSave {
    setup
        .recovery_key_to_save()
        .await
        .expect("read the recovery key to save")
        .expect("a recovery key to save")
}

/// What a person does on the save screen: read the key, tick the box,
/// continue. Answers the key they saved.
async fn confirm_saved(setup: &HostedSetup) -> String {
    let saved = to_save(setup).await.recovery_key;
    setup
        .confirm_recovery_key_saved()
        .await
        .expect("confirm the recovery key is saved");
    saved
}

/// Creates the vault and saves its recovery key: the whole of the no-vault
/// wizard after subscribing. Answers the recovery key.
async fn create_and_save(setup: &HostedSetup) -> String {
    setup.create_vault().await.expect("create the vault");
    confirm_saved(setup).await
}

/// The vault's key material exactly as the server stores it.
async fn stored_material(setup: &HostedSetup) -> serde_json::Value {
    let collection = setup.collection_id().expect("a resolved collection");
    let response = as_account(
        setup,
        reqwest::Method::GET,
        &format!("/api/collections/{collection}/key"),
    )
    .await;
    assert!(response.status().is_success(), "{}", response.status());
    response
        .json::<serde_json::Value>()
        .await
        .expect("key material JSON")["key"]
        .clone()
}

/// The key material is the recovery-key wrapping and nothing else: the KDF is
/// `{"kdf":"hkdf-sha256"}`, and no recovery envelope is stored.
fn assert_recovery_key_shape(material: &serde_json::Value) {
    assert_eq!(
        material["key_kdf"],
        serde_json::json!({ "kdf": "hkdf-sha256" }),
        "{material}"
    );
    for field in [
        "recovery_key_salt",
        "recovery_key_kdf",
        "recovery_encrypted_vault_key",
    ] {
        assert!(
            material.get(field).is_none_or(serde_json::Value::is_null),
            "{field} is still stored: {material}"
        );
    }
}

/// A v2 recovery key as the save screen shows it: 14 groups of 4.
fn assert_v2_shape(recovery_key: &str) {
    let groups: Vec<&str> = recovery_key.split('-').collect();
    assert_eq!(groups.len(), 14, "recovery key: {recovery_key}");
    assert!(groups.iter().all(|group| group.len() == 4));
}

/// One authenticated request outside the engine's own surface, for the
/// account controls a test needs and a shell never has.
async fn as_account(setup: &HostedSetup, method: reqwest::Method, path: &str) -> reqwest::Response {
    let token = setup.session().expect("session").token;
    crate::hosted_scenarios::test_http()
        .request(method.clone(), format!("{}{path}", setup.server_url()))
        .bearer_auth(token)
        .send()
        .await
        .unwrap_or_else(|error| panic!("{method} {path}: {error}"))
}

/// Subscribes unless the account already may write.
async fn entitled(setup: &HostedSetup) {
    if !setup
        .billing_status()
        .await
        .expect("billing status")
        .entitled
    {
        subscribe(setup).await;
    }
}

/// Pays through the mock web checkout, as `docs/Hosted test stack.md` says:
/// post the checkout URL's query back to it as a form. The provider's webhook
/// entitles the account; the app notices by waiting.
async fn subscribe(setup: &HostedSetup) {
    let url = url::Url::parse(&setup.begin_checkout().await.expect("begin checkout"))
        .expect("a checkout URL");
    let form = url.query().unwrap_or_default().to_owned();
    let mut target = url.clone();
    target.set_query(None);
    let response = test_http()
        .post(target)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .expect("complete the mock checkout");
    assert!(
        response.status().is_success(),
        "mock checkout: {}",
        response.status()
    );
    match setup
        .await_entitled(setup.request_wait())
        .await
        .expect("await entitled")
    {
        EntitlementOutcome::Entitled(status) => assert!(status.entitled),
        other => panic!("expected entitlement, got {other:?}"),
    }
}

/// An empty vault root, the way a device that has never synced starts.
fn fresh_vault() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "futo-hosted-connect-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("create the vault root");
    root
}

/// A vault mid-sync: one note already pushed, and the live checkpoint that
/// says so. Written as the file the engine reads rather than through
/// `ConnectedState`, which a test outside the crate cannot serialize — the
/// shape is `checkpoint::DiskState`.
fn live_vault() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "futo-hosted-signout-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("create the vault root");
    std::fs::write(
        root.join(".e2ee-state.json"),
        r#"{
  "version": 1,
  "object_map": {
    "grocery list.md": {
      "objectId": "object-1",
      "version": 4,
      "blobKey": "blob-1",
      "hash": "hash-of-the-list"
    }
  },
  "max_version": 9,
  "pull_cursor": 9,
  "collection_id": "collection-1"
}"#,
    )
    .expect("write the live checkpoint");
    root
}

/// A vault created by one device, its recovery key saved, and a second
/// device signed in to the same account holding nothing.
async fn a_vault_and_a_new_device(base: &str) -> TwoDevices {
    let first_secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &first_secrets).await;
    entitled(&phone).await;
    let recovery_key = create_and_save(&phone).await;

    let secrets = DeviceSecrets::new();
    let laptop = device_signed_in(base, &secrets).await;
    TwoDevices {
        first_secrets,
        laptop,
        secrets,
        recovery_key,
    }
}

struct TwoDevices {
    /// The device that created the vault, holding its key.
    first_secrets: Arc<DeviceSecrets>,
    /// The second device, signed in and holding nothing.
    laptop: Arc<HostedSetup>,
    secrets: Arc<DeviceSecrets>,
    recovery_key: String,
}

/// A different, well-formed recovery key: the same one with its first byte
/// flipped, re-checksummed by asking the engine to format it.
fn another_recovery_key(formatted: &str) -> String {
    use futo_notes_core::e2ee::RecoveryKey;
    let mut bytes: [u8; 32] = RecoveryKey::parse(formatted)
        .expect("the engine's own recovery key parses")
        .as_bytes()
        .try_into()
        .expect("the engine issues 32-byte recovery keys");
    bytes[0] ^= 0xFF;
    RecoveryKey::from_bytes(bytes).to_string()
}

/// [`as_account`] with a body.
async fn as_account_with_body(
    setup: &HostedSetup,
    method: reqwest::Method,
    path: &str,
    body: serde_json::Value,
) -> reqwest::Response {
    let token = setup.session().expect("session").token;
    crate::hosted_scenarios::test_http()
        .request(method.clone(), format!("{}{path}", setup.server_url()))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .unwrap_or_else(|error| panic!("{method} {path}: {error}"))
}
