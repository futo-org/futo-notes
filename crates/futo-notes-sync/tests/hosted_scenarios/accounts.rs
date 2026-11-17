//! How a test device signs in: the product's own `begin_sign_in` and
//! `complete_sign_in`, with a browser-shaped client standing in for the
//! system browser and the mock identity provider's `/test/authorize` standing
//! in for a person typing a password (`docs/Hosted test stack.md` in
//! futo-notes-server).

use std::sync::Arc;

use futo_notes_sync::{app_redirect_uri, HostedSetup};

use super::{device, test_http_builder, DeviceSecrets};

tokio::task_local! {
    /// The identity-provider `sub` this scenario signs in as on the real
    /// hosted stack, where every new `sub` is a new account. The stub has
    /// one account and ignores it.
    pub static ACCOUNT: String;
}

/// What the devices list calls a test device.
pub(super) const DEVICE_NAME: &str = "futo-notes-sync tests";

/// The redirect a test device signs in through: the dev build's app scheme,
/// which the API and the stub both allow and nothing ever opens.
pub(super) fn redirect_uri() -> String {
    app_redirect_uri(true)
}

/// This scenario's `sub`: its own account on the real stack.
pub(super) fn this_account() -> String {
    ACCOUNT
        .try_with(Clone::clone)
        .unwrap_or_else(|_| "stub-person".to_owned())
}

/// A device signed in to this scenario's account, region chosen.
pub(super) async fn device_signed_in(base: &str, secrets: &Arc<DeviceSecrets>) -> Arc<HostedSetup> {
    let setup = signed_in_device(base, secrets).await;
    let regions = setup.regions().await.expect("list regions");
    setup
        .choose_region(&regions[0].id)
        .await
        .expect("choose a region");
    setup
}

/// A device signed in to this scenario's account, nothing else done.
pub(super) async fn signed_in_device(base: &str, secrets: &Arc<DeviceSecrets>) -> Arc<HostedSetup> {
    let setup = device(base, secrets);
    sign_in_as(&setup, &this_account(), None).await;
    setup
}

/// The whole sign-in, as a shell drives it: begin, let the browser go round,
/// complete with the redirect it comes back to. `auth_time` plays a provider
/// that remembers a sign-in from then (Unix seconds).
pub(super) async fn sign_in_as(setup: &HostedSetup, sub: &str, auth_time: Option<i64>) {
    let url = setup
        .begin_sign_in(&redirect_uri(), false)
        .await
        .expect("begin sign in");
    let back = browse_to_redirect(&url, sub, auth_time).await;
    setup
        .complete_sign_in(&back, DEVICE_NAME)
        .await
        .expect("complete sign in");
}

/// Stands in for the browser: follows the sign-in from the API to the
/// provider, signs `sub` in through the provider's no-UI `/test/authorize`
/// door, and follows the API's callback to the app's redirect — which it
/// returns rather than opens, the way an OS hands it to the app.
pub(super) async fn browse_to_redirect(start: &str, sub: &str, auth_time: Option<i64>) -> String {
    let browser = test_http_builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("browser-shaped client");
    let follow = |url: url::Url| {
        let browser = browser.clone();
        async move {
            let response = browser.get(url.clone()).send().await.expect("sign-in hop");
            assert_eq!(
                response.status(),
                302,
                "{url} answered {}: {}",
                response.status(),
                response.text().await.unwrap_or_default()
            );
            let location = response.headers()["location"].to_str().unwrap().to_owned();
            url.join(&location).expect("a redirect URL")
        }
    };

    let mut authorize = follow(url::Url::parse(start).expect("a sign-in URL")).await;
    authorize.set_path("/test/authorize");
    {
        let mut query = authorize.query_pairs_mut();
        query
            .append_pair("sub", sub)
            .append_pair("email", &format!("{sub}@example.test"))
            .append_pair("name", sub);
        if let Some(auth_time) = auth_time {
            query.append_pair("auth_time", &auth_time.to_string());
        }
    }
    let callback = follow(authorize).await;
    follow(callback).await.into()
}
