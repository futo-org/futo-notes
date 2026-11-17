//! Signing in with FUTO, choosing a region, subscribing, and reading the
//! account's billing.

use super::accounts::{redirect_uri, this_account, DEVICE_NAME};
use super::*;

/// The capability document, not the address, decides which sign-in to offer.
pub async fn the_probe_offers_hosted_sign_in(base: &str) {
    assert_eq!(
        probe_sign_in_flow(base).await.expect("probe"),
        SignInFlow::Hosted {
            sells_subscriptions: true
        }
    );
}

/// The wizard's first half on a new account: sign in, choose a region, find
/// the account cannot write yet, pay, and watch the app notice on its own.
pub async fn sign_in_then_subscribe(base: &str) {
    let secrets = DeviceSecrets::new();
    let setup = device(base, &secrets);
    assert_eq!(setup.current_step().await.expect("step"), SetupStep::SignIn);

    sign_in_as(&setup, &this_account(), None).await;
    let session = setup.session().expect("a session");
    assert!(!session.token.is_empty());
    assert!(session.email.contains('@'), "email: {}", session.email);
    assert_eq!(secrets.held_token(), Some(session.token));
    assert!(secrets.held_storage_refresh().is_some());

    assert_eq!(
        setup.current_step().await.expect("step"),
        SetupStep::ChooseRegion
    );
    let regions = setup.regions().await.expect("regions");
    let account = setup
        .choose_region(&regions[0].id)
        .await
        .expect("choose a region");
    assert_eq!(
        account.region.map(|region| region.id),
        Some(regions[0].id.clone())
    );

    let before = setup.billing_status().await.expect("billing");
    assert!(!before.entitled);
    assert!(before.rails.web, "the test deployment sells on the web");
    assert!(!before.store_account_token.is_empty());
    assert_eq!(
        setup.current_step().await.expect("step"),
        SetupStep::Subscribe
    );

    subscribe(&setup).await;
    let after = setup.billing_status().await.expect("billing status");
    assert!(after.entitled);
    assert_eq!(after.status.as_deref(), Some("active"));
    assert_eq!(after.source, Some(futo_notes_sync::BillingSource::Web));
    assert_eq!(
        setup.current_step().await.expect("step"),
        SetupStep::CreateVault
    );
}

/// A phone often kills the app while the browser is in front. The redirect
/// then lands in a new process, which finishes the sign-in from what the old
/// one kept — and only once.
pub async fn a_sign_in_survives_the_app_dying_while_the_browser_is_open(base: &str) {
    let secrets = DeviceSecrets::new();
    let before_death = device(base, &secrets);
    let url = before_death
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin sign in");
    drop(before_death);

    let back = browse_to_redirect(&url, &this_account(), None).await;
    let session = reopened(base, &secrets)
        .complete_sign_in(&back, DEVICE_NAME)
        .await
        .expect("complete in the new process");
    assert_eq!(secrets.held_token(), Some(session.token));
    assert_eq!(
        reopened(base, &secrets).current_step().await.expect("step"),
        SetupStep::ChooseRegion
    );

    assert_eq!(
        reopened(base, &secrets)
            .complete_sign_in(&back, DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignInMismatch,
        "a spent sign-in completed twice"
    );
}

/// A redirect that is not the one this device is waiting for — another
/// `state`, another address — is refused, sends nothing, and leaves the
/// sign-in in progress to finish.
pub async fn a_redirect_that_is_not_this_devices_changes_nothing(base: &str) {
    let secrets = DeviceSecrets::new();
    let setup = device(base, &secrets);
    let url = setup
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin sign in");
    let back = browse_to_redirect(&url, &this_account(), None).await;
    let forged = url::Url::parse(&back)
        .unwrap()
        .query_pairs()
        .map(|(name, value)| match name.as_ref() {
            "state" => (name.into_owned(), "forged".to_owned()),
            _ => (name.into_owned(), value.into_owned()),
        })
        .collect::<Vec<_>>();
    let mut forged_url = url::Url::parse(&redirect_uri()).unwrap();
    forged_url.query_pairs_mut().extend_pairs(&forged);
    let elsewhere = back.replacen("tech.futo.notes.dev:", "tech.futo.notes:", 1);

    for stray in [forged_url.to_string(), elsewhere, "not a url".to_owned()] {
        assert_eq!(
            setup
                .complete_sign_in(&stray, DEVICE_NAME)
                .await
                .unwrap_err(),
            HostedError::SignInMismatch,
            "{stray}"
        );
    }
    assert!(secrets.held_token().is_none(), "a stray redirect signed in");

    setup
        .complete_sign_in(&back, DEVICE_NAME)
        .await
        .expect("the real redirect still completes");
}

/// The provider's refusal comes back on the redirect, ends the sign-in, and
/// is named rather than reported as a network failure.
pub async fn a_refused_sign_in_ends_it(base: &str) {
    let secrets = DeviceSecrets::new();
    let setup = device(base, &secrets);
    let url = setup
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin sign in");
    let state = url::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .expect("the sign-in URL carries a state");
    let mut refused = url::Url::parse(&redirect_uri()).unwrap();
    refused
        .query_pairs_mut()
        .append_pair("error", "access_denied")
        .append_pair("state", &state);

    assert_eq!(
        setup
            .complete_sign_in(refused.as_str(), DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignInRefused {
            error: "access_denied".into()
        }
    );
    assert_eq!(
        setup
            .complete_sign_in(refused.as_str(), DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignInMismatch,
        "a refused sign-in is over"
    );

    // A deployment that admits new accounts only from approved email domains
    // says so on the redirect, and the app names it rather than offering the
    // same sign-in again.
    let url = setup
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin another sign in");
    let state = url::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .expect("the sign-in URL carries a state");
    let mut not_allowed = url::Url::parse(&redirect_uri()).unwrap();
    not_allowed
        .query_pairs_mut()
        .append_pair("error", "signup_not_allowed")
        .append_pair("state", &state);
    assert_eq!(
        setup
            .complete_sign_in(not_allowed.as_str(), DEVICE_NAME)
            .await
            .unwrap_err(),
        HostedError::SignUpNotAllowed
    );
}

/// The name the app signs in with is what the devices list shows, and the
/// list says which session is this device's.
pub async fn the_devices_list_names_this_device(base: &str) {
    let setup = signed_in(base).await;
    let sessions = setup.sessions().await.expect("sessions");
    let current: Vec<_> = sessions.iter().filter(|session| session.current).collect();
    assert_eq!(current.len(), 1, "{sessions:?}");
    assert_eq!(current[0].device_name.as_deref(), Some(DEVICE_NAME));
}

/// An account that may already write is never sent to pay again — a second
/// checkout would open a second subscription.
pub async fn an_entitled_account_is_not_sent_to_pay_again(base: &str) {
    let setup = signed_in(base).await;
    subscribe(&setup).await;
    assert_eq!(
        setup.begin_checkout().await.unwrap_err(),
        HostedError::AlreadySubscribed
    );
}

/// "Manage subscription" for a web subscription is a URL to open and nothing
/// else: this app writes no billing state.
pub async fn the_account_card_can_open_the_billing_portal(base: &str) {
    let setup = signed_in(base).await;
    subscribe(&setup).await;
    let portal = setup.billing_portal().await.expect("a portal URL");
    assert!(
        portal.starts_with("http"),
        "a portal URL a browser can open, got {portal}"
    );
}

/// A lapsed subscription is a fact the account card reads, not a failure.
/// The session still works and reads are never gated.
pub async fn a_lapsed_subscription_is_readable_and_not_a_sign_out(base: &str) {
    let setup = signed_in(base).await;
    subscribe(&setup).await;

    let lapsed = lapse(&setup).await;

    assert!(!lapsed.entitled, "a lapsed account may not write");
    assert_ne!(lapsed.status.as_deref(), Some("active"));
    assert!(setup.session().is_some(), "a lapse is not a sign-out");
    assert!(!setup.billing_status().await.expect("read again").entitled);
}

/// Stub-only: the test stack configures no store providers. A store purchase
/// entitles the account and is then managed in that store, never the web
/// portal; one bound to another FUTO account is refused and moves nothing.
pub async fn stub_store_purchases_bind_to_the_account(base: &str) {
    let setup = signed_in(base).await;
    assert_eq!(
        setup
            .submit_app_store_transaction("bogus")
            .await
            .unwrap_err(),
        HostedError::InvalidPurchase
    );
    assert_eq!(
        setup
            .submit_play_purchase(
                futo_notes_sync::HOSTED_SUBSCRIPTION_PRODUCT_ID,
                "owned-elsewhere"
            )
            .await
            .unwrap_err(),
        HostedError::StoreSubscriptionOwnedElsewhere
    );
    assert!(!setup.billing_status().await.expect("billing").entitled);

    let billing = setup
        .submit_app_store_transaction("a-signed-transaction")
        .await
        .expect("submit the purchase");
    assert!(billing.entitled);
    assert_eq!(
        billing.source,
        Some(futo_notes_sync::BillingSource::AppStore)
    );
    assert_eq!(
        setup.billing_portal().await.unwrap_err(),
        HostedError::ManagedByStore
    );
}
