//! The no-vault and vault-exists shapes: create a vault and save its recovery
//! key, or unlock one.

use super::*;

// ── The no-vault shape: subscribe, create a vault, save the recovery key ──

/// The whole of the first wizard shape. Every step the person lands on is
/// computed from what the server says. Creating asks for nothing; the
/// recovery key it makes is shown until the person confirms saving it.
pub async fn a_fresh_account_creates_a_vault(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;

    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::Subscribe,
        "an account with no vault cannot skip subscribing: writing the vault key is gated"
    );
    subscribe(&phone).await;
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::CreateVault
    );

    phone.create_vault().await.expect("create the vault");
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::SaveRecoveryKey
    );
    let shown = to_save(&phone).await;
    assert_v2_shape(&shown.recovery_key);
    assert!(!shown.replaces_old, "a new vault has no old recovery key");
    assert!(
        secrets.held_vault_key().is_some(),
        "the device kept the key before the save screen"
    );
    assert!(secrets.held_token().is_some(), "the device kept the token");

    phone
        .confirm_recovery_key_saved()
        .await
        .expect("confirm saved");
    assert_eq!(phone.current_step().await.expect("step"), SetupStep::Ready);
    assert_eq!(
        secrets.held_pending_recovery_key(),
        None,
        "a confirmed recovery key is still on the device"
    );

    // The server holds one wrapping, under the recovery key, and nothing else.
    assert_recovery_key_shape(&stored_material(&phone).await);
}

/// The recovery key is shown until it is confirmed — the same key, from a
/// reopened app too — and never after. A second create is refused, because a
/// second vault key would orphan every note already encrypted under the first.
pub async fn the_recovery_key_is_shown_until_confirmed_and_never_after(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    phone.create_vault().await.expect("create the vault");

    let shown = to_save(&phone).await;
    let reopened_shows = to_save(&reopened(base, &secrets)).await;
    assert_eq!(reopened_shows, shown, "a reopened app shows another key");

    phone
        .confirm_recovery_key_saved()
        .await
        .expect("confirm saved");
    assert_eq!(
        phone.recovery_key_to_save().await.expect("read"),
        None,
        "the key was shown again after it was confirmed"
    );
    assert_eq!(
        reopened(base, &secrets)
            .recovery_key_to_save()
            .await
            .expect("read"),
        None
    );
    // Confirming again is not an error: there is just nothing left.
    phone
        .confirm_recovery_key_saved()
        .await
        .expect("confirm again");

    assert_eq!(
        phone.create_vault().await.unwrap_err(),
        HostedError::VaultAlreadyExists
    );
    assert_eq!(
        reopened(base, &secrets).create_vault().await.unwrap_err(),
        HostedError::VaultAlreadyExists
    );
    assert_eq!(
        secrets.held_pending_recovery_key(),
        None,
        "a refused create left a recovery key to save"
    );
}

/// Writing the vault key is entitlement-gated, so an account that has not paid
/// is told that in as many words rather than meeting a bare `402` later — and
/// the recovery key written for the refused create is gone again.
pub async fn creating_a_vault_without_a_subscription_is_refused(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;

    assert_eq!(
        phone.create_vault().await.unwrap_err(),
        HostedError::NotEntitled
    );
    assert!(
        secrets.held_vault_key().is_none(),
        "a refused create kept a key for a vault that does not exist"
    );
    assert!(
        !phone.has_unsaved_recovery_key().await.expect("read"),
        "a refused create left a recovery key to save"
    );
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::Subscribe
    );
}

/// The app dies after the server took the vault's key material and before the
/// vault key reached the keychain. The recovery key was kept first, so the
/// next launch opens the vault with it, keeps the vault key, and shows the
/// save screen — rather than a vault nobody can open.
pub async fn a_killed_create_resumes_on_the_save_screen(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    phone.create_vault().await.expect("create the vault");
    let vault_key = secrets.held_vault_key().expect("a key after create");
    let shown = to_save(&phone).await;
    secrets.forget_vault_key();

    let relaunched = reopened(base, &secrets);
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::SaveRecoveryKey
    );
    assert_eq!(
        secrets.held_vault_key(),
        Some(vault_key),
        "the resumed create did not keep the vault's key"
    );
    assert_eq!(to_save(&relaunched).await, shown);
    confirm_saved(&relaunched).await;
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::Ready
    );
}

/// The app dies right after keeping the recovery key, before the server heard
/// anything. The record survives the restart; there is still no vault, so the
/// person is asked to create one, and creating writes over the leftover.
pub async fn a_create_killed_before_its_write_starts_over(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    secrets.die_after_pending_write();
    assert!(phone.create_vault().await.is_err(), "the create was killed");
    let leftover = secrets
        .held_pending_recovery_key()
        .expect("the recovery key was kept before the write");
    assert_eq!(secrets.held_vault_key(), None);

    let relaunched = reopened(base, &secrets);
    assert!(relaunched.has_unsaved_recovery_key().await.expect("read"));
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::CreateVault,
        "nothing reached the server, so there is still no vault"
    );
    relaunched.create_vault().await.expect("create the vault");
    assert_ne!(
        secrets.held_pending_recovery_key(),
        Some(leftover),
        "the leftover recovery key was not replaced"
    );
    let recovery_key = confirm_saved(&relaunched).await;
    assert_eq!(
        relaunched.current_step().await.expect("step"),
        SetupStep::Ready
    );

    // And the key the person saved is the one that opens the vault.
    let laptop = signed_in(base).await;
    laptop
        .unlock_with_recovery_key(&recovery_key)
        .await
        .expect("the saved recovery key opens the vault");
}

// ── The vault-exists shape: a second device unlocks ──

/// A device that does not hold the vault key gets in with the recovery key,
/// and ends up indistinguishable from the device that created the vault —
/// with no recovery key of its own to save.
pub async fn a_second_device_unlocks_with_the_recovery_key(base: &str) {
    let two = a_vault_and_a_new_device(base).await;
    let laptop = &two.laptop;
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Unlock {
            has_recovery_key: true
        }
    );

    // A real recovery key — check characters and all — for some other vault.
    let someone_elses = another_recovery_key(&two.recovery_key);
    assert_eq!(
        laptop
            .unlock_with_recovery_key(&someone_elses)
            .await
            .unwrap_err(),
        HostedError::WrongRecoveryKey
    );
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Unlock {
            has_recovery_key: true
        },
        "a wrong key is not a half-unlocked device"
    );

    laptop
        .unlock_with_recovery_key(&two.recovery_key)
        .await
        .expect("unlock with the recovery key");

    assert_eq!(laptop.current_step().await.expect("step"), SetupStep::Ready);
    assert_eq!(
        two.secrets.held_vault_key(),
        two.first_secrets.held_vault_key()
    );
    assert!(!laptop.has_unsaved_recovery_key().await.expect("read"));
}
