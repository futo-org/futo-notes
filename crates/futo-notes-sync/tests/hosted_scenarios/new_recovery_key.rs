//! Issuing a new recovery key from the account card.

use super::*;

// ── Issuing a new recovery key ──
//
// A re-wrap of the same vault key under a fresh recovery key. It asks for no
// current secret — the device holds the key — and the old recovery key stops
// working, because the vault keeps exactly one wrapping (ADR 0003,
// decision 10).

/// The new key goes through the same save screen, saying it replaced the old
/// one, and survives a restart until confirmed. Afterwards the old key is
/// refused and the new one opens the vault; the vault key never changed
/// (parent spec user story 32).
pub async fn a_new_recovery_key_invalidates_the_old_one(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device_signed_in(base, &secrets).await;
    entitled(&phone).await;
    let first = create_and_save(&phone).await;
    let vault_key = secrets.held_vault_key().expect("a key after create");

    phone
        .new_recovery_key()
        .await
        .expect("issue a new recovery key");
    assert_eq!(
        reopened(base, &secrets).current_step().await.expect("step"),
        SetupStep::SaveRecoveryKey,
        "a new recovery key not yet saved is shown again after a restart"
    );
    let shown = to_save(&phone).await;
    assert!(
        shown.replaces_old,
        "the save screen must say the old key stopped"
    );
    assert_v2_shape(&shown.recovery_key);
    assert_ne!(shown.recovery_key, first, "the same recovery key came back");
    let second = confirm_saved(&phone).await;
    assert_eq!(phone.current_step().await.expect("step"), SetupStep::Ready);
    assert_eq!(
        secrets.held_vault_key(),
        Some(vault_key),
        "a new recovery key changed the vault key",
    );

    let laptop = signed_in(base).await;
    assert_eq!(
        laptop.unlock_with_recovery_key(&first).await.unwrap_err(),
        HostedError::WrongRecoveryKey,
        "the old recovery key still opens the vault",
    );
    laptop
        .unlock_with_recovery_key(&second)
        .await
        .expect("unlock with the new recovery key");
    assert_recovery_key_shape(&stored_material(&phone).await);
}

/// Two devices, one revision token. The second one writes against what it
/// last read, is refused rather than overwriting, keeps no recovery key from
/// the refused write, and lands on the retry — which is the whole of "retry
/// after re-read" (ADR 0003, decision 10).
pub async fn a_stale_recovery_key_revision_is_refused(base: &str) {
    let two = a_vault_and_a_new_device(base).await;
    let laptop = &two.laptop;
    laptop
        .unlock_with_recovery_key(&two.recovery_key)
        .await
        .expect("unlock the second device");
    assert_eq!(laptop.current_step().await.expect("step"), SetupStep::Ready);

    let phone = reopened(base, &two.first_secrets);
    phone
        .new_recovery_key()
        .await
        .expect("the first device issues a new recovery key");
    let from_the_phone = confirm_saved(&phone).await;

    assert_eq!(
        laptop.new_recovery_key().await.unwrap_err(),
        HostedError::VaultKeyChangedElsewhere,
    );
    assert!(
        !laptop.has_unsaved_recovery_key().await.expect("read"),
        "the refused write left a recovery key to save"
    );
    // Nothing half-wrote: the vault still takes the phone's key.
    let bystander = signed_in(base).await;
    bystander
        .unlock_with_recovery_key(&from_the_phone)
        .await
        .expect("the refused write left the first device's key in place");

    // The same press again, with no re-read asked of the caller.
    laptop
        .new_recovery_key()
        .await
        .expect("retrying after the conflict lands");
    let from_the_laptop = confirm_saved(laptop).await;

    let fresh = signed_in(base).await;
    assert_eq!(
        fresh
            .unlock_with_recovery_key(&from_the_phone)
            .await
            .unwrap_err(),
        HostedError::WrongRecoveryKey,
        "the retry did not replace the wrapping",
    );
    fresh
        .unlock_with_recovery_key(&from_the_laptop)
        .await
        .expect("the retry's recovery key opens the vault");
}

/// Device A issues a key and does not confirm it; device B then issues its
/// own. A's key no longer opens anything, so A is not sent back to save it:
/// its record is dropped and A is simply ready.
pub async fn a_pending_key_replaced_elsewhere_is_dropped(base: &str) {
    let two = a_vault_and_a_new_device(base).await;
    two.laptop
        .unlock_with_recovery_key(&two.recovery_key)
        .await
        .expect("unlock the second device");

    let phone = reopened(base, &two.first_secrets);
    phone.new_recovery_key().await.expect("A issues a key");
    let laptop = reopened(base, &two.secrets);
    laptop.new_recovery_key().await.expect("B issues a key");

    assert_eq!(
        reopened(base, &two.first_secrets)
            .current_step()
            .await
            .expect("step"),
        SetupStep::Ready
    );
    assert_eq!(two.first_secrets.held_pending_recovery_key(), None);
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::SaveRecoveryKey,
        "B's own key is still the one to save"
    );
}

/// A device that does not hold the vault key has nothing to re-wrap, says so,
/// and writes nothing.
pub async fn a_locked_device_cannot_issue_a_new_recovery_key(base: &str) {
    let two = a_vault_and_a_new_device(base).await;
    assert_eq!(
        two.laptop.current_step().await.expect("step"),
        SetupStep::Unlock {
            has_recovery_key: true
        }
    );
    assert_eq!(
        two.laptop.new_recovery_key().await.unwrap_err(),
        HostedError::VaultLocked
    );
    assert_eq!(two.secrets.held_pending_recovery_key(), None);
    two.laptop
        .unlock_with_recovery_key(&two.recovery_key)
        .await
        .expect("the vault still takes the original key");
}

/// Two devices, both set up.
async fn a_vault_on_two_devices(
    base: &str,
) -> (
    Arc<DeviceSecrets>,
    Arc<HostedSetup>,
    Arc<DeviceSecrets>,
    Arc<HostedSetup>,
) {
    let two = a_vault_and_a_new_device(base).await;
    two.laptop
        .unlock_with_recovery_key(&two.recovery_key)
        .await
        .expect("unlock the second device");
    let phone = reopened(base, &two.first_secrets);
    (two.first_secrets, phone, two.secrets, two.laptop)
}

/// User story 33: a new recovery key on one device reaches no other one. The
/// second device's key, its step, and its live session are all exactly where
/// they were, and nobody told it anything happened.
pub async fn a_new_recovery_key_leaves_another_device_untouched(base: &str) {
    let (phone_secrets, phone, laptop_secrets, laptop) = a_vault_on_two_devices(base).await;

    let root = fresh_vault();
    let sync = SyncSession::new();
    laptop
        .connect_sync(&sync, &root)
        .await
        .expect("connect the second device's sync");
    let before = sync.snapshot().await.expect("a connected session");

    phone
        .new_recovery_key()
        .await
        .expect("the other device issues a new recovery key");

    assert_eq!(
        laptop_secrets.held_vault_key(),
        phone_secrets.held_vault_key(),
        "the vault key moved out from under a device that was not asked",
    );
    assert!(sync.is_connected().await, "the running session was demoted");
    let after = sync.snapshot().await.expect("still a connected session");
    assert_eq!(
        after.vault_key, before.vault_key,
        "the live session's vault key changed under it",
    );
    assert_eq!(after.collection_id, before.collection_id);
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Ready,
        "a new recovery key on another device sent this one back to the wizard",
    );

    std::fs::remove_dir_all(&root).ok();
}

/// The same story with the part a person would actually notice: the untouched
/// device still pushes a note after the change. Real-server only — the hosted
/// stub mounts the setup routes and nothing else, so there is no object API on
/// it to sync against.
#[allow(
    dead_code,
    reason = "registered by the real-server runner alone; see the doc comment"
)]
pub async fn a_new_recovery_key_leaves_another_device_syncing(base: &str) {
    let (phone_secrets, phone, laptop_secrets, laptop) = a_vault_on_two_devices(base).await;

    // The second device syncs, the way a real one does.
    let root = fresh_vault();
    let sync = SyncSession::new();
    laptop
        .connect_sync(&sync, &root)
        .await
        .expect("connect the second device's sync");
    std::fs::write(root.join("before.md"), "written before the change").expect("write a note");
    let before = sync_once(&sync, &root).await;
    assert_eq!(before.uploaded, 1, "{before:?}");

    phone
        .new_recovery_key()
        .await
        .expect("the other device issues a new recovery key");

    // Nothing reached this device: same key, same session, same step.
    assert_eq!(
        laptop_secrets.held_vault_key(),
        phone_secrets.held_vault_key(),
        "the vault key moved out from under a device that was not asked",
    );
    assert!(sync.is_connected().await, "the running session was demoted");
    assert_eq!(
        laptop.current_step().await.expect("step"),
        SetupStep::Ready,
        "a new recovery key on another device sent this one back to the wizard",
    );

    // And it still syncs, which is the part a person would notice.
    std::fs::write(root.join("after.md"), "written after the change").expect("write a note");
    let after = sync_once(&sync, &root).await;
    assert_eq!(after.uploaded, 1, "{after:?}");
    assert!(after.failures.is_empty(), "{after:?}");

    std::fs::remove_dir_all(&root).ok();
}

/// One ordinary sync cycle, with the progress and pre-write hooks a shell
/// passes doing nothing.
async fn sync_once(sync: &SyncSession, root: &std::path::Path) -> futo_notes_sync::SyncSummary {
    let progress: &futo_notes_sync::Progress = &|_| {};
    let pre_write: &futo_notes_sync::PreWrite = &|_| {};
    sync.sync(root, progress, pre_write)
        .await
        .expect("a sync cycle")
}
