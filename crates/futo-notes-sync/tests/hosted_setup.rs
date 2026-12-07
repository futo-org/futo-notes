//! The hosted setup flow against an in-test stub of the server's hosted
//! routes. This is the run CI gets; the same scenarios run against the real
//! hosted test stack in `hosted_stack.rs` when one is up.
//!
//! Each test gets its own stub, so the account state one scenario leaves
//! behind cannot reach the next.

mod hosted_scenarios;
mod hosted_stub;

use hosted_scenarios as scenarios;
use hosted_stub::HostedStub;

macro_rules! against_the_stub {
    ($($name:ident,)+) => {
        $(
            #[tokio::test]
            async fn $name() {
                let stub = HostedStub::start().await;
                scenarios::$name(&stub.url()).await;
            }
        )+
    };
}

against_the_stub! {
    // Signing in, the region, and billing.
    the_probe_offers_hosted_sign_in,
    sign_in_then_subscribe,
    a_sign_in_survives_the_app_dying_while_the_browser_is_open,
    a_redirect_that_is_not_this_devices_changes_nothing,
    a_refused_sign_in_ends_it,
    the_devices_list_names_this_device,
    an_entitled_account_is_not_sent_to_pay_again,
    the_account_card_can_open_the_billing_portal,
    a_lapsed_subscription_is_readable_and_not_a_sign_out,
    stub_store_purchases_bind_to_the_account,
    // The account's lifecycle.
    a_region_is_chosen_once,
    deleting_the_account_asks_to_sign_in_again_then_restores,
    stub_a_purge_that_started_cannot_be_restored,
    revoking_a_device_signs_it_out,
    a_revoked_device_forgets_its_vault_and_signs_in_to_another_account,
    a_sign_in_to_another_account_is_refused_while_the_vault_key_is_held,
    // The vault doors.
    a_fresh_account_creates_a_vault,
    the_recovery_key_is_shown_until_confirmed_and_never_after,
    creating_a_vault_without_a_subscription_is_refused,
    a_killed_create_resumes_on_the_save_screen,
    a_create_killed_before_its_write_starts_over,
    a_second_device_unlocks_with_the_recovery_key,
    quitting_mid_wizard_resumes_at_the_right_step,
    signing_out_forgets_the_key_the_token_and_the_live_state,
    the_sign_in_after_signing_out_asks_for_credentials,
    a_set_up_vault_starts_syncing,
    a_locked_device_cannot_start_syncing,
    finishing_hosted_setup_clears_the_self_hosted_password,
    a_finished_wizard_is_recognised_without_the_network,
    // QR pairing.
    pairing_hands_the_vault_key_to_a_new_device,
    a_scanned_code_sends_nothing_until_the_person_confirms,
    a_scan_that_is_not_a_pairing_code_sends_nothing,
    a_pairing_this_account_cannot_reach_is_refused,
    a_pairing_can_only_be_answered_once,
    collecting_the_key_spends_the_pairing,
    leaving_the_pairing_screen_cancels_the_wait,
    another_accounts_live_pairing_is_refused,
    // Stub-only: the real relay's window is a fixed five minutes.
    an_expired_pairing_code_is_its_own_error,
    // Issuing a new recovery key.
    a_new_recovery_key_invalidates_the_old_one,
    a_stale_recovery_key_revision_is_refused,
    a_pending_key_replaced_elsewhere_is_dropped,
    a_locked_device_cannot_issue_a_new_recovery_key,
    a_new_recovery_key_leaves_another_device_untouched,
    // Vaults an earlier client wrapped under a vault password.
    a_legacy_vault_unlocks_by_its_recovery_key_and_is_moved,
    a_legacy_vault_without_a_recovery_key_offers_only_pairing,
    an_unlocked_device_gives_a_bare_password_vault_a_recovery_key,
    a_lapsed_legacy_vault_still_reaches_ready,
    a_lapsed_bare_password_vault_still_reaches_ready,
    // The regional transport: blobs in the region, rotating storage tokens,
    // receipts, batches, billing, and the account states that stop sync.
    a_note_round_trips_through_the_region,
    a_pending_deletion_stops_sync_until_restored,
    a_lapsed_account_reads_and_writes_again_once_resubscribed,
    a_first_sync_of_many_notes_goes_up_as_a_batch,
    stub_a_first_sync_is_one_batch_upload_and_one_claim,
    stub_a_lost_token_answer_keeps_the_device_signed_in,
    stub_an_expired_access_token_is_renewed_once,
    stub_a_reused_refresh_token_signs_in_again_and_keeps_the_vault,
    stub_a_spent_receipt_lands_the_note_once,
    stub_a_lost_create_answer_lands_the_note_once,
    stub_no_region_is_its_own_error,
}
