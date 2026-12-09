//! The hosted projection: lossless, and the engine's own rules.

use super::*;

/// The billing projection is lossless: a shell renders the account card
/// from these fields and has no second source for any of them.
#[test]
fn the_billing_projection_carries_every_field() {
    let projected = BillingStatus::from(sync::BillingStatus {
        entitled: true,
        status: Some("grace".into()),
        source: Some(sync::BillingSource::Play),
        product_id: Some("futo.notes.sync.monthly".into()),
        expires_at: Some("2026-12-01T00:00:00Z".into()),
        grace_until: Some("2026-12-17T00:00:00Z".into()),
        will_renew: true,
        store_account_token: "token".into(),
        rails: sync::BillingRails {
            web: true,
            app_store: false,
            play: true,
        },
    });

    assert!(projected.entitled);
    assert_eq!(projected.status.as_deref(), Some("grace"));
    assert!(matches!(projected.source, Some(BillingSource::Play)));
    assert_eq!(
        projected.product_id.as_deref(),
        Some("futo.notes.sync.monthly")
    );
    assert_eq!(
        projected.expires_at.as_deref(),
        Some("2026-12-01T00:00:00Z")
    );
    assert_eq!(
        projected.grace_until.as_deref(),
        Some("2026-12-17T00:00:00Z")
    );
    assert!(projected.will_renew);
    assert_eq!(projected.store_account_token, "token");
    assert!(projected.rails.web && !projected.rails.app_store && projected.rails.play);
}

/// The purchase-surface rule is the engine's, projected unchanged.
#[test]
fn the_purchase_surface_is_the_engines_rule() {
    let all = || BillingRails {
        web: true,
        app_store: true,
        play: true,
    };
    let ios = hosted_purchase_surface(HostedDistribution::IosAppStore, all());
    assert!(ios.app_store && !ios.web_checkout && !ios.play);
    let play = hosted_purchase_surface(HostedDistribution::AndroidPlay, all());
    assert!(play.play && !play.web_checkout && !play.app_store);
    let direct = hosted_purchase_surface(HostedDistribution::AndroidDirect, all());
    assert!(direct.web_checkout && !direct.play && !direct.app_store);
}

/// Both phone shells buy one product, and it is not the license's.
#[test]
fn the_store_subscription_has_one_id_apart_from_the_license() {
    assert_eq!(
        hosted_subscription_product_id(),
        "com.futo.notes.sync.monthly"
    );
    assert_ne!(
        hosted_subscription_product_id(),
        crate::license_app_store_product_id()
    );
}

/// The pending deletion reaches a shell as its own variant, with its date.
#[test]
fn a_pending_deletion_is_named_with_its_date() {
    assert!(matches!(
        HostedError::from(sync::HostedError::AccountPendingDeletion {
            purge_at: Some("2026-12-17T00:00:00Z".into())
        }),
        HostedError::AccountPendingDeletion { purge_at: Some(date) } if date == "2026-12-17T00:00:00Z"
    ));
}

/// A scanned code reaches a native shell as a handle it cannot build, so
/// the only way to the relay is through the confirmation sheet.
#[test]
fn a_scanned_code_carries_what_the_confirmation_sheet_shows() {
    let client = HostedSetupClient::at(
        "https://pairing.example".into(),
        Box::new(StubSecrets(None)),
    )
    .expect("client");
    // A payload in the engine's own format: the version tag, 32 bytes of key
    // and 32 bytes of code secret as unpadded base64url, and the two
    // self-reported strings.
    let code = concat!(
        r#"{"futo_notes_pairing":2,"id":"pairing-1","#,
        r#""public_key":"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc","#,
        r#""code_secret":"CAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAg","#,
        r#""device_name":"Kitchen laptop","platform":"desktop"}"#,
    );

    let request = client.complete_pairing(code.into()).expect("parse");
    assert_eq!(request.device_name(), "Kitchen laptop");
    assert_eq!(request.platform(), "desktop");

    assert!(matches!(
        client.complete_pairing("not a pairing code".into()),
        Err(HostedError::PairingCodeInvalid)
    ));
}

/// A secret store holding only a fixed vault key (or none), for the
/// projections that never write one.
struct StubSecrets(Option<Vec<u8>>);
impl VaultSecretStore for StubSecrets {
    fn vault_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError> {
        Ok(self.0.clone())
    }
    fn set_vault_key(&self, _key: Vec<u8>) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_session_token(&self, _token: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_session_token(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn storage_refresh_token(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_storage_refresh_token(&self, _token: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_storage_refresh_token(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn vault_account(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_vault_account(&self, _user_id: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_vault_account(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn pending_sign_in(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_pending_sign_in(&self, _pending: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_pending_sign_in(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn fresh_sign_in(&self) -> Result<bool, SecretStoreError> {
        Ok(false)
    }
    fn set_fresh_sign_in(&self, _due: bool) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn pending_recovery_key(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_pending_recovery_key(&self, _pending: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_pending_recovery_key(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
}

/// A shell's store hands back bytes, and a wrong length is caught here
/// rather than becoming a key that encrypts notes nothing can read.
#[test]
fn a_stored_key_of_the_wrong_length_is_refused() {
    let secrets = ShellSecrets(Arc::new(StubSecrets(Some(vec![1, 2, 3]))));
    assert!(VaultSecrets::vault_key(&secrets)
        .unwrap_err()
        .contains("expected 32"));
}

/// The two steps a shell branches on to show the save screen and the unlock
/// doors reach it with what they carry.
#[test]
fn the_recovery_key_steps_map_through() {
    assert!(matches!(
        SetupStep::from(sync::SetupStep::SaveRecoveryKey),
        SetupStep::SaveRecoveryKey
    ));
    for has_recovery_key in [true, false] {
        assert!(matches!(
            SetupStep::from(sync::SetupStep::Unlock { has_recovery_key }),
            SetupStep::Unlock { has_recovery_key: carried } if carried == has_recovery_key
        ));
    }
}

/// A shell's store keeps the record the engine wrote and hands it back
/// verbatim; the save screen survives a restart only if that round trip
/// through the adapter holds. None of it needs the network.
#[tokio::test]
async fn the_recovery_key_to_save_round_trips_through_a_shell_store() {
    let pending = Arc::new(std::sync::Mutex::new(None));
    let client = HostedSetupClient::at(
        "http://127.0.0.1:9".into(),
        Box::new(PendingOnly(Arc::clone(&pending))),
    )
    .expect("client");
    assert!(!Arc::clone(&client)
        .has_unsaved_recovery_key()
        .await
        .expect("read"));
    assert!(Arc::clone(&client)
        .recovery_key_to_save()
        .await
        .expect("read")
        .is_none());

    *pending.lock().unwrap() =
        Some(r#"{"key":"0000-0000-0000-0000","replaces_old":true}"#.to_owned());
    assert!(Arc::clone(&client)
        .has_unsaved_recovery_key()
        .await
        .expect("read"));
    let to_save = Arc::clone(&client)
        .recovery_key_to_save()
        .await
        .expect("read")
        .expect("a key to save");
    assert_eq!(to_save.recovery_key, "0000-0000-0000-0000");
    assert!(to_save.replaces_old);

    Arc::clone(&client)
        .confirm_recovery_key_saved()
        .await
        .expect("confirm");
    assert_eq!(*pending.lock().unwrap(), None);
}

/// A store that keeps only the recovery key to save.
struct PendingOnly(Arc<std::sync::Mutex<Option<String>>>);
impl VaultSecretStore for PendingOnly {
    fn vault_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError> {
        Ok(None)
    }
    fn set_vault_key(&self, _key: Vec<u8>) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_session_token(&self, _token: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_session_token(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn storage_refresh_token(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_storage_refresh_token(&self, _token: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_storage_refresh_token(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn vault_account(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_vault_account(&self, _user_id: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_vault_account(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn pending_sign_in(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(None)
    }
    fn set_pending_sign_in(&self, _pending: String) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete_pending_sign_in(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn fresh_sign_in(&self) -> Result<bool, SecretStoreError> {
        Ok(false)
    }
    fn set_fresh_sign_in(&self, _due: bool) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn pending_recovery_key(&self) -> Result<Option<String>, SecretStoreError> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set_pending_recovery_key(&self, pending: String) -> Result<(), SecretStoreError> {
        *self.0.lock().unwrap() = Some(pending);
        Ok(())
    }
    fn delete_pending_recovery_key(&self) -> Result<(), SecretStoreError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), SecretStoreError> {
        Ok(())
    }
}

/// Issue #279: a sheet dismissed after the shell's call but before the
/// spawned body first runs still ends that wait. On a current-thread
/// runtime the body cannot run between the one poll (the shell's call) and
/// the cancel, so no server is needed: a wait that polled would fail for
/// want of a session instead of answering `Cancelled`.
#[tokio::test]
async fn a_cancel_before_the_wait_starts_ends_it() {
    use std::future::Future;

    let client = HostedSetupClient::at("http://127.0.0.1:1".into(), Box::new(StubSecrets(None)))
        .expect("client");
    let mut paying = Box::pin(Arc::clone(&client).await_entitled());
    std::future::poll_fn(|context| {
        assert!(paying.as_mut().poll(context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;

    client.cancel_wait();

    assert!(matches!(paying.await, Ok(EntitlementOutcome::Cancelled)));
}
