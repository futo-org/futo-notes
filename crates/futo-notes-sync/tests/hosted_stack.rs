//! The hosted scenarios against the real hosted service: the `api`,
//! `storage` and `mock-oidc` binaries a futo-notes-server release ships, run
//! by its test-stack bundle (`hosted-stack.sh up`, which prints the
//! `HOSTED_STACK_*` lines this reads). Gated on `HOSTED_STACK_API_URL`:
//!
//!   eval "$(futo-notes-hosted-stack/hosted-stack.sh env | sed 's/^/export /')"
//!   cargo test -p futo-notes-sync --test hosted_stack -- --ignored
//!
//! The scenarios are the ones `tests/hosted_setup.rs` runs against the stub,
//! less the `stub_` ones that steer the stub into faults; here each signs in
//! through mock-oidc's `/test/authorize` as a fresh `sub`, so each is its own
//! account, and subscribes through the mock web checkout.

// Shared with `hosted_setup.rs`, which also runs the stub-only scenarios.
#[allow(dead_code, unused_imports)]
mod hosted_scenarios;

#[allow(clippy::print_stderr)] // A test helper, not a #[test]: allow-print-in-tests misses it.
fn stack_or_skip(test: &str) -> Option<String> {
    match std::env::var("HOSTED_STACK_API_URL") {
        Ok(api) if !api.trim().is_empty() => Some(api.trim().trim_end_matches('/').to_owned()),
        _ => {
            eprintln!("[skip] {test}: set HOSTED_STACK_API_URL (hosted-stack.sh up prints it)");
            None
        }
    }
}

macro_rules! against_the_stack {
    ($($name:ident,)+) => {
        $(
            #[tokio::test]
            #[ignore = "requires the hosted test stack (HOSTED_STACK_API_URL)"]
            async fn $name() {
                let Some(api) = stack_or_skip(stringify!($name)) else {
                    return;
                };
                let sub = format!("{}-{}", stringify!($name), uuid::Uuid::now_v7());
                hosted_scenarios::ACCOUNT
                    .scope(sub, hosted_scenarios::$name(&api))
                    .await;
            }
        )+
    };
}

against_the_stack! {
    the_probe_offers_hosted_sign_in,
    sign_in_then_subscribe,
    a_sign_in_survives_the_app_dying_while_the_browser_is_open,
    a_redirect_that_is_not_this_devices_changes_nothing,
    a_refused_sign_in_ends_it,
    the_devices_list_names_this_device,
    an_entitled_account_is_not_sent_to_pay_again,
    the_account_card_can_open_the_billing_portal,
    a_lapsed_subscription_is_readable_and_not_a_sign_out,
    a_region_is_chosen_once,
    deleting_the_account_asks_to_sign_in_again_then_restores,
    revoking_a_device_signs_it_out,
    a_revoked_device_forgets_its_vault_and_signs_in_to_another_account,
    a_sign_in_to_another_account_is_refused_while_the_vault_key_is_held,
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
    pairing_hands_the_vault_key_to_a_new_device,
    a_scanned_code_sends_nothing_until_the_person_confirms,
    a_scan_that_is_not_a_pairing_code_sends_nothing,
    a_pairing_this_account_cannot_reach_is_refused,
    a_pairing_can_only_be_answered_once,
    collecting_the_key_spends_the_pairing,
    leaving_the_pairing_screen_cancels_the_wait,
    another_accounts_live_pairing_is_refused,
    a_new_recovery_key_invalidates_the_old_one,
    a_stale_recovery_key_revision_is_refused,
    a_pending_key_replaced_elsewhere_is_dropped,
    a_locked_device_cannot_issue_a_new_recovery_key,
    a_new_recovery_key_leaves_another_device_untouched,
    a_new_recovery_key_leaves_another_device_syncing,
    a_legacy_vault_unlocks_by_its_recovery_key_and_is_moved,
    a_legacy_vault_without_a_recovery_key_offers_only_pairing,
    an_unlocked_device_gives_a_bare_password_vault_a_recovery_key,
    a_lapsed_legacy_vault_still_reaches_ready,
    a_lapsed_bare_password_vault_still_reaches_ready,
    a_note_round_trips_through_the_region,
    a_pending_deletion_stops_sync_until_restored,
    a_lapsed_account_reads_and_writes_again_once_resubscribed,
    a_first_sync_of_many_notes_goes_up_as_a_batch,
}
