//! The account's own lifecycle: its region, its devices, and deleting and
//! restoring it.

use super::accounts::{redirect_uri, this_account, DEVICE_NAME};
use super::*;

/// A region is chosen once, for the user, by the first step read after
/// sign-in. A later choice — another device, or a retry after a lost answer —
/// is not an error: the account comes back with the region it actually has.
pub async fn a_region_is_chosen_once(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = signed_in_device(base, &secrets).await;
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::Subscribe,
        "no step asks for a region"
    );
    let chosen = phone
        .account()
        .await
        .expect("account")
        .region
        .expect("a region was chosen")
        .id;

    let regions = phone.regions().await.expect("regions");
    let again = phone
        .choose_region(&regions.last().expect("a region").id)
        .await
        .expect("a second choice is not an error");
    assert_eq!(again.region.map(|region| region.id), Some(chosen));
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::Subscribe
    );
}

/// Deleting the account needs a recent sign-in. An old one is refused with
/// the instruction to sign in again; a reauthenticating sign-in then lets the
/// delete through, the wizard shows the pending deletion with its date, and
/// restoring puts the account back where it was.
pub async fn deleting_the_account_asks_to_sign_in_again_then_restores(base: &str) {
    let secrets = DeviceSecrets::new();
    let phone = device(base, &secrets);
    let an_hour_ago = time::OffsetDateTime::now_utc().unix_timestamp() - 3600;
    sign_in_as(&phone, &this_account(), Some(an_hour_ago)).await;
    let regions = phone.regions().await.expect("regions");
    phone.choose_region(&regions[0].id).await.expect("region");

    assert_eq!(
        phone.delete_account().await.unwrap_err(),
        HostedError::ReauthenticationRequired
    );

    // A provider that does not actually ask again is caught on the way back.
    let stale = phone
        .begin_sign_in(&redirect_uri(), true)
        .await
        .expect("begin reauthentication");
    let back = browse_to_redirect(&stale, &this_account(), Some(an_hour_ago)).await;
    assert_eq!(
        phone
            .complete_sign_in(&back, DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::ReauthenticationRequired
    );

    let fresh = phone
        .begin_sign_in(&redirect_uri(), true)
        .await
        .expect("begin reauthentication");
    let back = browse_to_redirect(&fresh, &this_account(), None).await;
    phone
        .complete_sign_in(&back, DEVICE_NAME)
        .await
        .expect("reauthenticate");
    assert_eq!(
        phone.sessions().await.expect("sessions").len(),
        1,
        "the session the reauthentication replaced is still signed in"
    );

    let deleted = phone.delete_account().await.expect("delete the account");
    let purge_at = deleted.deletion.expect("a pending deletion").purge_at;
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::PendingDeletion { purge_at }
    );

    let restored = phone.restore_account().await.expect("restore");
    assert!(restored.deletion.is_none());
    assert_eq!(
        phone.current_step().await.expect("step"),
        SetupStep::Subscribe
    );
    // Restoring again changes nothing, so a retry after a lost answer is safe.
    phone.restore_account().await.expect("restore again");
}

/// Stub-only: the grace period cannot be run out on the test stack from a
/// client test. Past it, restore is refused by name.
pub async fn stub_a_purge_that_started_cannot_be_restored(base: &str) {
    let phone = signed_in(base).await;
    phone.delete_account().await.expect("delete");
    test_http()
        .post(format!("{base}/stub/faults"))
        .json(&serde_json::json!({ "purge_started": 1 }))
        .send()
        .await
        .expect("set stub faults");
    assert_eq!(
        phone.restore_account().await.unwrap_err(),
        HostedError::PurgeStarted
    );
}

/// Revoking another device signs it out and leaves this one alone; revoking
/// this device's own session signs this device out the way sign-out does.
pub async fn revoking_a_device_signs_it_out(base: &str) {
    let TwoDevices {
        first_secrets: phone_secrets,
        laptop,
        secrets: laptop_secrets,
        ..
    } = a_vault_and_a_new_device(base).await;
    let phone = reopened(base, &phone_secrets);
    let laptop_session = laptop
        .sessions()
        .await
        .expect("sessions")
        .into_iter()
        .find(|session| session.current)
        .expect("the laptop's own session");

    let root = fresh_vault();
    assert_eq!(
        phone
            .revoke_session(&SyncSession::new(), &root, &laptop_session.id)
            .await
            .expect("revoke the laptop"),
        futo_notes_sync::RevokeOutcome::Revoked
    );
    assert_eq!(
        reopened(base, &laptop_secrets)
            .current_step()
            .await
            .expect("step"),
        SetupStep::SignIn,
        "the revoked laptop is still signed in"
    );
    assert_eq!(
        phone
            .revoke_session(&SyncSession::new(), &root, &laptop_session.id)
            .await
            .unwrap_err(),
        HostedError::SessionNotFound
    );

    let own = phone
        .sessions()
        .await
        .expect("sessions")
        .into_iter()
        .find(|session| session.current)
        .expect("the phone's own session");
    assert_eq!(
        phone
            .revoke_session(&SyncSession::new(), &root, &own.id)
            .await
            .expect("revoke this device"),
        futo_notes_sync::RevokeOutcome::SignedOut
    );
    assert!(phone.session().is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// A vault key belongs to one account. A device holding one does not take a
/// session for another account — a person who reauthenticates as the wrong
/// account, or whose browser fills in another one — and keeps the session it
/// had; changing accounts is signing out first.
pub async fn a_sign_in_to_another_account_is_refused_while_the_vault_key_is_held(base: &str) {
    let phone = super::regional::first_device(base).await;
    let before = phone.secrets.held_token();
    let url = phone
        .setup
        .begin_sign_in(&redirect_uri(), true)
        .await
        .expect("begin sign in");
    let back = browse_to_redirect(&url, &format!("{}-other", this_account()), None).await;

    assert_eq!(
        phone
            .setup
            .complete_sign_in(&back, DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignInAccountChanged
    );
    assert_eq!(
        phone.secrets.held_token(),
        before,
        "the session was replaced"
    );
    assert_eq!(
        reopened(base, &phone.secrets)
            .current_step()
            .await
            .expect("step"),
        SetupStep::Ready
    );
}

/// A device revoked from another one keeps its vault key and the account it
/// belongs to, so it refuses a sign-in to any other account. "Forget this
/// vault" — the sign-in screen's way out — forgets the key, the account and
/// every token, leaves the notes on disk, and lets the device sign in to a
/// different account from scratch.
pub async fn a_revoked_device_forgets_its_vault_and_signs_in_to_another_account(base: &str) {
    let TwoDevices {
        first_secrets: phone_secrets,
        laptop,
        secrets: laptop_secrets,
        recovery_key,
    } = a_vault_and_a_new_device(base).await;
    laptop
        .unlock_with_recovery_key(&recovery_key)
        .await
        .expect("the laptop unlocks");
    let laptop_session = laptop
        .sessions()
        .await
        .expect("sessions")
        .into_iter()
        .find(|session| session.current)
        .expect("the laptop's own session");
    let root = fresh_vault();
    std::fs::write(root.join("grocery list.md"), "milk").expect("a note on disk");
    reopened(base, &phone_secrets)
        .revoke_session(&SyncSession::new(), &fresh_vault(), &laptop_session.id)
        .await
        .expect("revoke the laptop");

    let revoked = reopened(base, &laptop_secrets);
    assert_eq!(
        revoked.current_step().await.expect("step"),
        SetupStep::SignIn
    );
    assert!(
        revoked.holds_vault().await.expect("holds"),
        "a revoked device no longer reports the vault it still holds"
    );
    let other = format!("{}-other", this_account());
    let url = revoked
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin sign in");
    let back = browse_to_redirect(&url, &other, None).await;
    assert_eq!(
        revoked
            .complete_sign_in(&back, DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignInAccountChanged
    );

    revoked
        .forget_vault(&SyncSession::new(), &root)
        .await
        .expect("forget this vault");
    assert!(!revoked.holds_vault().await.expect("holds"));
    assert_eq!(laptop_secrets.held_vault_key(), None);
    assert_eq!(laptop_secrets.held_token(), None);
    assert_eq!(laptop_secrets.held_storage_refresh(), None);
    assert_eq!(laptop_secrets.vault_account().unwrap(), None);
    assert_eq!(
        std::fs::read_to_string(root.join("grocery list.md")).expect("the note"),
        "milk",
        "forgetting the vault touched the notes on disk"
    );

    let fresh = reopened(base, &laptop_secrets);
    sign_in_as(&fresh, &other, None).await;
    assert_ne!(fresh.current_step().await.expect("step"), SetupStep::SignIn);
    let _ = std::fs::remove_dir_all(&root);
}
