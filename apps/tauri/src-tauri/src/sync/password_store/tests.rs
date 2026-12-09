use super::qa_store::MemoryStore as MemStore;
use super::*;
use std::collections::HashMap;
use std::sync::Mutex;

// Exercises the REAL OS keyring backend end-to-end. `#[ignore]` so the
// normal/CI test run never touches the live Secret Service / Keychain —
// run it by hand on a machine with a secret store:
//   cargo test -p futo-notes-tauri -- --ignored keyring_backend_roundtrips
// Uses a unique account and deletes it, so it leaves no residue.
#[test]
#[ignore = "touches the real OS secret store"]
fn keyring_backend_roundtrips_and_cleans_up() {
    let account = format!(
        "futo-notes-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let store = KeyringStore;
    assert_eq!(store.get(&account).unwrap(), None, "clean start");
    store.set(&account, "roundtrip-secret").unwrap();
    assert_eq!(
        store.get(&account).unwrap(),
        Some("roundtrip-secret".to_owned())
    );
    store.delete(&account).unwrap();
    assert_eq!(store.get(&account).unwrap(), None, "cleaned up");
    // Idempotent delete of a now-missing entry.
    store.delete(&account).unwrap();
}

#[test]
fn distinct_vault_roots_do_not_share_a_secret() {
    // Guards the debug/production data-safety split (M3): the dev
    // `fake-notes` vault and the prod `futo-notes` vault get separate
    // keyring entries because the account is the notes-root path.
    let store = MemStore::default();
    set_impl(&store, Path::new("/home/u/Documents/fake-notes"), "dev-pw").unwrap();
    assert_eq!(
        get_impl(&store, Path::new("/home/u/Documents/futo-notes")).unwrap(),
        None
    );
    assert_eq!(
        get_impl(&store, Path::new("/home/u/Documents/fake-notes")).unwrap(),
        Some("dev-pw".to_owned())
    );
}

#[test]
fn deleting_the_password_or_token_clears_it_and_a_second_delete_is_harmless() {
    // Both deletes back real commands (`e2ee_password_delete`,
    // `e2ee_session_token_delete`) and must hit the same account their
    // getter reads; signing out twice must not error.
    let store = MemStore::default();
    let root = Path::new("/vault");
    set_impl(&store, root, "hunter2").unwrap();
    session_token_set_impl(&store, root, "session-abc").unwrap();

    delete_impl(&store, root).unwrap();
    session_token_delete_impl(&store, root).unwrap();
    assert_eq!(get_impl(&store, root).unwrap(), None);
    assert_eq!(session_token_get_impl(&store, root).unwrap(), None);

    delete_impl(&store, root).unwrap();
    session_token_delete_impl(&store, root).unwrap();
}

#[test]
fn the_password_account_is_still_the_bare_notes_root_path() {
    // Storage compatibility, not cosmetics: v2.0.3 and every earlier release
    // keyed the saved sync password by the bare notes-root path and the
    // self-hosted session token by `session-token:<root>`. Changing either
    // strands an existing user's saved credentials on upgrade.
    let store = MemStore::default();
    let root = Path::new("/home/u/Documents/futo-notes");

    store
        .set("/home/u/Documents/futo-notes", "saved-by-v2.0.3")
        .unwrap();
    store
        .set(
            "session-token:/home/u/Documents/futo-notes",
            "token-by-v2.0.3",
        )
        .unwrap();
    assert_eq!(
        get_impl(&store, root).unwrap().as_deref(),
        Some("saved-by-v2.0.3")
    );
    assert_eq!(
        session_token_get_impl(&store, root).unwrap().as_deref(),
        Some("token-by-v2.0.3")
    );

    set_impl(&store, root, "new-password").unwrap();
    session_token_set_impl(&store, root, "new-token").unwrap();
    assert_eq!(
        store
            .get("/home/u/Documents/futo-notes")
            .unwrap()
            .as_deref(),
        Some("new-password")
    );
    assert_eq!(
        store
            .get("session-token:/home/u/Documents/futo-notes")
            .unwrap()
            .as_deref(),
        Some("new-token")
    );
}

// ── Hosted secrets ───────────────────────────────────────────────────

use futo_notes_sync::VaultSecrets;
use std::sync::Arc;

const A_KEY: [u8; VAULT_KEY_BYTES] = [7u8; VAULT_KEY_BYTES];

/// A store that also records every call, so a test can say a write was an
/// overwrite and never a delete followed by an add.
#[derive(Default, Clone)]
struct Recording {
    entries: Arc<Mutex<HashMap<String, String>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl SecretStore for Recording {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.entries.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("set {account}"));
        self.entries
            .lock()
            .unwrap()
            .insert(account.to_owned(), secret.to_owned());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("delete {account}"));
        self.entries.lock().unwrap().remove(account);
        Ok(())
    }
}

const SERVER: &str = "https://notes.futo.cloud";

fn hosted_at(store: &Recording, root: &str, server: &str) -> KeyringVaultSecrets {
    KeyringVaultSecrets {
        root: root.into(),
        server: server.to_owned(),
        store: Box::new(store.clone()),
    }
}

fn hosted(store: &Recording, root: &str) -> KeyringVaultSecrets {
    hosted_at(store, root, SERVER)
}

/// Every hosted secret, written, so a test can look at what is left.
fn fill(secrets: &KeyringVaultSecrets) {
    secrets.set_vault_key(&A_KEY).unwrap();
    secrets.set_session_token("session-abc").unwrap();
    secrets.set_storage_refresh_token("refresh-1").unwrap();
    secrets
        .set_region_endpoint("https://us-east.example")
        .unwrap();
    secrets.set_vault_account("user-1").unwrap();
    secrets.set_pending_sign_in("{pending}").unwrap();
    secrets.set_pending_recovery_key("{recovery}").unwrap();
}

#[test]
fn every_hosted_secret_round_trips_in_its_own_slot() {
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    fill(&secrets);
    assert_eq!(secrets.vault_key().unwrap(), Some(A_KEY));
    assert_eq!(
        secrets.session_token().unwrap().as_deref(),
        Some("session-abc")
    );
    assert_eq!(
        secrets.storage_refresh_token().unwrap().as_deref(),
        Some("refresh-1")
    );
    assert_eq!(
        secrets.region_endpoint().unwrap().as_deref(),
        Some("https://us-east.example")
    );
    assert_eq!(secrets.vault_account().unwrap().as_deref(), Some("user-1"));
    assert_eq!(
        secrets.pending_sign_in().unwrap().as_deref(),
        Some("{pending}")
    );
    assert_eq!(
        secrets.pending_recovery_key().unwrap().as_deref(),
        Some("{recovery}")
    );
    assert!(!secrets.fresh_sign_in().unwrap());
    secrets.set_fresh_sign_in(true).unwrap();
    assert!(secrets.fresh_sign_in().unwrap());
    secrets.set_fresh_sign_in(false).unwrap();
    assert!(!secrets.fresh_sign_in().unwrap());
    let accounts: std::collections::HashSet<_> = HostedSlot::ALL
        .iter()
        .map(|slot| slot.account(SERVER, Path::new("/vault")))
        .collect();
    assert_eq!(accounts.len(), HostedSlot::ALL.len(), "one entry per slot");
}

#[test]
fn a_rotated_refresh_token_overwrites_in_place() {
    // The engine writes the replacement before it uses the access token it
    // came with; a delete-then-add could leave a crash with no token.
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    secrets.set_storage_refresh_token("refresh-1").unwrap();
    secrets.set_pending_sign_in("{first}").unwrap();
    store.calls.lock().unwrap().clear();

    secrets.set_storage_refresh_token("refresh-2").unwrap();
    secrets.set_pending_sign_in("{second}").unwrap();

    assert_eq!(
        *store.calls.lock().unwrap(),
        vec![
            format!("set storage-refresh|{SERVER}|/vault"),
            format!("set sign-in-pending|{SERVER}|/vault"),
        ]
    );
    assert_eq!(
        secrets.storage_refresh_token().unwrap().as_deref(),
        Some("refresh-2")
    );
}

#[test]
fn the_hosted_session_is_not_the_token_the_webview_reads() {
    // `e2ee_session_token_get` hands `session-token:` to the self-hosted
    // flow in the webview; a hosted token there would reach it too.
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    secrets.set_session_token("hosted-session").unwrap();
    assert_eq!(
        session_token_get_impl(&store, Path::new("/vault")).unwrap(),
        None
    );

    session_token_set_impl(&store, Path::new("/vault"), "self-hosted").unwrap();
    assert_eq!(
        secrets.session_token().unwrap().as_deref(),
        Some("hosted-session")
    );
}

#[test]
fn deleting_each_hosted_secret_leaves_the_others_and_a_second_delete_is_harmless() {
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    set_impl(&store, Path::new("/vault"), "hunter2").unwrap();
    fill(&secrets);

    secrets.delete_vault_key().unwrap();
    assert_eq!(secrets.vault_key().unwrap(), None);
    assert_eq!(
        secrets.session_token().unwrap().as_deref(),
        Some("session-abc")
    );
    assert_eq!(
        get_impl(&store, Path::new("/vault")).unwrap().as_deref(),
        Some("hunter2")
    );

    secrets.delete_session_token().unwrap();
    secrets.delete_storage_refresh_token().unwrap();
    secrets.delete_region_endpoint().unwrap();
    secrets.delete_vault_account().unwrap();
    secrets.delete_pending_sign_in().unwrap();
    secrets.delete_pending_recovery_key().unwrap();
    assert_eq!(secrets.pending_recovery_key().unwrap(), None);
    assert!(store
        .entries
        .lock()
        .unwrap()
        .keys()
        .all(|account| account == "/vault"));

    secrets.delete_pending_sign_in().unwrap();
    secrets.delete_pending_recovery_key().unwrap();
    secrets.delete_session_token().unwrap();
}

#[test]
fn distinct_vault_roots_do_not_share_a_hosted_secret() {
    // The M3 dev/prod split again, for every hosted slot.
    let store = Recording::default();
    fill(&hosted(&store, "/home/u/Documents/fake-notes"));
    let prod = hosted(&store, "/home/u/Documents/futo-notes");
    assert_eq!(prod.vault_key().unwrap(), None);
    assert_eq!(prod.session_token().unwrap(), None);
    assert_eq!(prod.storage_refresh_token().unwrap(), None);
    assert_eq!(prod.region_endpoint().unwrap(), None);
    assert_eq!(prod.vault_account().unwrap(), None);
    assert_eq!(prod.pending_sign_in().unwrap(), None);
    assert_eq!(prod.pending_recovery_key().unwrap(), None);
}

#[test]
fn a_stored_vault_key_of_the_wrong_length_is_an_error_not_a_short_key() {
    let store = Recording::default();
    store
        .set(
            &HostedSlot::VaultKey.account(SERVER, Path::new("/vault")),
            &hex::encode([1u8; 16]),
        )
        .unwrap();
    let error = hosted(&store, "/vault").vault_key().unwrap_err();
    assert!(error.contains("16 bytes"), "unexpected error: {error}");
}

#[test]
fn a_stored_vault_key_that_is_not_hex_is_an_error() {
    let store = Recording::default();
    store
        .set(
            &HostedSlot::VaultKey.account(SERVER, Path::new("/vault")),
            "not hex at all",
        )
        .unwrap();
    let error = hosted(&store, "/vault").vault_key().unwrap_err();
    assert!(error.contains("not hex"), "unexpected error: {error}");
}

#[test]
fn another_server_finds_none_of_this_servers_secrets() {
    // A setup pointed elsewhere — by a webview, or a debug override — must
    // have nothing of this vault's to send there.
    let store = Recording::default();
    fill(&hosted(&store, "/vault"));
    let elsewhere = hosted_at(&store, "/vault", "https://evil.example");
    assert_eq!(elsewhere.vault_key().unwrap(), None);
    assert_eq!(elsewhere.session_token().unwrap(), None);
    assert_eq!(elsewhere.storage_refresh_token().unwrap(), None);
    assert_eq!(elsewhere.pending_sign_in().unwrap(), None);
    assert_eq!(elsewhere.pending_recovery_key().unwrap(), None);
}

#[test]
fn a_relative_root_keeps_no_secret() {
    // A relative "root" spelled like a hosted account would otherwise read
    // that entry back through the password commands.
    let store = Recording::default();
    let root = Path::new("hosted-session|https://notes.futo.cloud|/vault");
    assert!(get_impl(&store, root).is_err());
    assert!(set_impl(&store, root, "x").is_err());
    assert!(session_token_get_impl(&store, root).is_err());
    assert!(KeyringVaultSecrets::for_vault(root.into(), SERVER, Path::new("/data")).is_err());
}

#[test]
fn a_hosted_connect_clears_the_self_hosted_session_token_too() {
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    set_impl(&store, Path::new("/vault"), "hunter2").unwrap();
    session_token_set_impl(&store, Path::new("/vault"), "old-session").unwrap();

    secrets.delete_sync_password().unwrap();

    assert_eq!(get_impl(&store, Path::new("/vault")).unwrap(), None);
    assert_eq!(
        session_token_get_impl(&store, Path::new("/vault")).unwrap(),
        None
    );
}

#[test]
fn clearing_the_sync_password_leaves_the_hosted_secrets_alone() {
    // What `VaultSecrets::delete_sync_password` does here: a hosted connect
    // must end this vault's self-hosted password and nothing else — the
    // secrets it just saved have to survive it.
    let store = Recording::default();
    let secrets = hosted(&store, "/vault");
    set_impl(&store, Path::new("/vault"), "hunter2").unwrap();
    fill(&secrets);

    secrets.delete_sync_password().unwrap();

    assert_eq!(get_impl(&store, Path::new("/vault")).unwrap(), None);
    assert_eq!(secrets.vault_key().unwrap(), Some(A_KEY));
    assert_eq!(
        secrets.storage_refresh_token().unwrap().as_deref(),
        Some("refresh-1")
    );
}

#[test]
fn a_re_granted_portal_vault_asks_for_the_password_again() {
    // Pins the documented trade-off in this module's header rather than
    // leaving it as prose: the account is the path, and a folder re-picked
    // after its grant was revoked comes back under a new document id, so
    // that recovery re-prompts. If this ever starts returning the old
    // secret, the account scheme changed and the header needs rewriting.
    let store = MemStore::default();
    set_impl(&store, Path::new("/run/user/1000/doc/A1b2C3/Notes"), "pw").unwrap();
    assert_eq!(
        get_impl(&store, Path::new("/run/user/1000/doc/Z9y8X7/Notes")).unwrap(),
        None
    );
}
