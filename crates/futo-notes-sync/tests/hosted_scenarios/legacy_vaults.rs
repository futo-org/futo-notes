//! Vaults an earlier client made: the vault key wrapped under a vault password
//! with Argon2id, with or without a recovery envelope beside it. Nobody is
//! asked for that password any more. Such a vault opens by its (v1) recovery
//! key or from a paired device, and the first device holding its key moves it
//! off the password wrapping.

use futo_notes_core::e2ee::{self, KeyKdf, RecoveryKey};

use super::*;

/// What an earlier client wrote, written here by hand.
struct LegacyVault {
    vault_key: [u8; 32],
    /// The v1 recovery key, when the vault has a recovery envelope.
    recovery_key: Option<String>,
}

/// Claims this account's vault with the material an earlier client wrote: a
/// real Argon2id password envelope, and a real v1 recovery envelope when
/// `with_recovery_key`. The account must be entitled; `setup` writes the
/// material and is left not holding the key.
async fn a_legacy_vault(setup: &HostedSetup, with_recovery_key: bool) -> LegacyVault {
    assert_eq!(
        setup.current_step().await.expect("step"),
        SetupStep::CreateVault
    );
    let vault_key = e2ee::generate_vault_key();
    let salt = e2ee::generate_salt();
    let password_key = e2ee::derive_argon2id_key(
        "an earlier client's vault password",
        &salt,
        e2ee::ARGON2ID_MEMORY_KIB,
        e2ee::ARGON2ID_PASSES,
        e2ee::ARGON2ID_LANES,
    )
    .expect("Argon2id");
    let mut body = serde_json::json!({
        "key_salt": hex(&salt),
        "key_kdf": KeyKdf::argon2id_default(),
        "encrypted_vault_key": hex(&e2ee::aes_gcm_encrypt(&password_key, &vault_key).unwrap()),
    });
    let recovery_key = with_recovery_key.then(|| {
        // 16 random bytes, which is what a v1 recovery key is.
        let recovery_key = RecoveryKey::from_v1_bytes(e2ee::generate_salt());
        let salt = e2ee::generate_salt();
        let wrap_key = recovery_key.derive_wrap_key(&salt);
        body["recovery_key_salt"] = hex(&salt).into();
        body["recovery_key_kdf"] = serde_json::json!({ "kdf": "hkdf-sha256" });
        body["recovery_encrypted_vault_key"] =
            hex(&e2ee::aes_gcm_encrypt(&wrap_key, &vault_key).unwrap()).into();
        recovery_key.to_string()
    });
    let collection = setup.collection_id().expect("a resolved collection");
    let response = as_account_with_body(
        setup,
        reqwest::Method::PUT,
        &format!("/api/collections/{collection}/key"),
        body,
    )
    .await;
    assert!(response.status().is_success(), "{}", response.status());
    let stored = stored_material(setup).await;
    assert_eq!(stored["key_kdf"]["kdf"], "argon2id", "{stored}");
    LegacyVault {
        vault_key,
        recovery_key,
    }
}

/// The device that set the legacy vault up with an earlier build: it holds
/// the vault key, and no recovery key to save.
fn holding_the_key(setup: &HostedSetup, secrets: &DeviceSecrets, legacy: &LegacyVault) {
    secrets.hold_vault_key(legacy.vault_key, &setup.session().expect("session").user_id);
}

/// A legacy vault with a recovery envelope opens with its v1 recovery key and
/// is never asked for its password. The first unlocked device then moves the
/// envelope into the primary fields byte for byte, dropping the password
/// wrapping, and the same v1 key keeps opening the vault from a fresh device.
pub async fn a_legacy_vault_unlocks_by_its_recovery_key_and_is_moved(base: &str) {
    let writer = signed_in(base).await;
    entitled(&writer).await;
    let legacy = a_legacy_vault(&writer, true).await;
    let recovery_key = legacy.recovery_key.clone().expect("a v1 recovery key");
    assert_eq!(
        recovery_key.split('-').count(),
        7,
        "a v1 key: {recovery_key}"
    );
    let before = stored_material(&writer).await;

    let secrets = DeviceSecrets::new();
    let laptop = device_signed_in(base, &secrets).await;
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Unlock {
            has_recovery_key: true
        }
    );
    laptop
        .unlock_with_recovery_key(&recovery_key)
        .await
        .expect("the v1 recovery key opens the legacy vault");
    assert_eq!(secrets.held_vault_key(), Some(legacy.vault_key));

    assert_eq!(laptop.current_step().await.expect("step"), SetupStep::Ready);
    assert!(
        !laptop.has_unsaved_recovery_key().await.expect("read"),
        "moving the envelope issued a new key nobody asked for"
    );
    let after = stored_material(&laptop).await;
    assert_recovery_key_shape(&after);
    assert_eq!(after["key_salt"], before["recovery_key_salt"]);
    assert_eq!(
        after["encrypted_vault_key"],
        before["recovery_encrypted_vault_key"]
    );

    let fresh_secrets = DeviceSecrets::new();
    let fresh = device_signed_in(base, &fresh_secrets).await;
    fresh
        .unlock_with_recovery_key(&recovery_key)
        .await
        .expect("the same v1 key opens the moved wrapping");
    assert_eq!(fresh_secrets.held_vault_key(), Some(legacy.vault_key));
    assert_eq!(fresh.current_step().await.expect("step"), SetupStep::Ready);
}

/// A legacy vault with no recovery envelope has no recovery door: the unlock
/// step says so, a typed key is refused as `NoRecoveryKey`, and a device that
/// holds the key pairs the new one in.
pub async fn a_legacy_vault_without_a_recovery_key_offers_only_pairing(base: &str) {
    let phone_secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &phone_secrets).await;
    entitled(&phone).await;
    let legacy = a_legacy_vault(&phone, false).await;
    holding_the_key(&phone, &phone_secrets, &legacy);

    let secrets = DeviceSecrets::new();
    let laptop = device_signed_in(base, &secrets).await;
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Unlock {
            has_recovery_key: false
        }
    );
    assert_eq!(
        laptop
            .unlock_with_recovery_key(&RecoveryKey::generate().to_string())
            .await
            .unwrap_err(),
        HostedError::NoRecoveryKey
    );

    let code = laptop
        .begin_pairing("Kitchen laptop")
        .await
        .expect("begin pairing");
    let request = laptop.request_wait();
    let waiting = tokio::spawn({
        let laptop = Arc::clone(&laptop);
        async move { laptop.await_pairing(request).await }
    });
    let scanned = phone
        .complete_pairing(&code.payload)
        .expect("read the scanned code");
    phone.confirm_pairing(&scanned).await.expect("confirm");
    assert_eq!(
        waiting.await.expect("join").expect("await pairing"),
        PairingOutcome::Paired
    );
    assert_eq!(secrets.held_vault_key(), Some(legacy.vault_key));
}

/// A device holding the key of a legacy vault with no recovery envelope gives
/// it one: a new v2 recovery key, shown on the save screen (not as a
/// replacement — there was none), and the password wrapping is gone.
pub async fn an_unlocked_device_gives_a_bare_password_vault_a_recovery_key(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    let legacy = a_legacy_vault(&phone, false).await;
    holding_the_key(&phone, &secrets, &legacy);

    let relaunched = reopened(base, &secrets);
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::SaveRecoveryKey
    );
    let shown = to_save(&relaunched).await;
    assert!(
        !shown.replaces_old,
        "a password-only vault had no recovery key"
    );
    assert_v2_shape(&shown.recovery_key);
    let recovery_key = confirm_saved(&relaunched).await;
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::Ready
    );
    assert_recovery_key_shape(&stored_material(&relaunched).await);

    let fresh_secrets = DeviceSecrets::new();
    let fresh = device_signed_in(base, &fresh_secrets).await;
    fresh
        .unlock_with_recovery_key(&recovery_key)
        .await
        .expect("the new recovery key opens the vault");
    assert_eq!(fresh_secrets.held_vault_key(), Some(legacy.vault_key));
}

/// The move is best effort. A lapsed account cannot write key material, so
/// the vault stays exactly as it was — and the device still reaches `Ready`,
/// because a rewrite never stops a device that can already sync.
pub async fn a_lapsed_legacy_vault_still_reaches_ready(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    let legacy = a_legacy_vault(&phone, true).await;
    holding_the_key(&phone, &secrets, &legacy);
    let before = stored_material(&phone).await;
    assert!(!lapse(&phone).await.entitled);

    assert_eq!(
        reopened(base, &secrets).current_step().await.expect("step"),
        SetupStep::Ready
    );
    assert_eq!(stored_material(&phone).await, before);
    assert!(!phone.has_unsaved_recovery_key().await.expect("read"));
}

/// The same with no recovery envelope, where the rewrite would have issued a
/// recovery key: the refused write leaves no key to save behind it.
pub async fn a_lapsed_bare_password_vault_still_reaches_ready(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    let legacy = a_legacy_vault(&phone, false).await;
    holding_the_key(&phone, &secrets, &legacy);
    let before = stored_material(&phone).await;
    assert!(!lapse(&phone).await.entitled);

    assert_eq!(
        reopened(base, &secrets).current_step().await.expect("step"),
        SetupStep::Ready
    );
    assert_eq!(stored_material(&phone).await, before);
    assert_eq!(
        secrets.held_pending_recovery_key(),
        None,
        "a refused rewrite left a recovery key nobody can use"
    );
}
