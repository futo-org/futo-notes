//! How a test device gets a signed-in account: minted by the stub, or signed
//! in through the real stack's mock identity provider.

use std::sync::Arc;

use futo_notes_sync::HostedSetup;

use super::{device, test_http, test_http_builder, DeviceSecrets};

/// What the OIDC token exchange hands a signed-in app.
#[derive(serde::Deserialize)]
pub(super) struct Minted {
    pub(super) token: String,
    pub(super) storage_refresh_token: String,
}

tokio::task_local! {
    /// The identity-provider `sub` this scenario signs in as on the real
    /// hosted stack, where every new `sub` is a new account. The stub has
    /// one account and ignores it.
    pub static ACCOUNT: String;
}

/// Signs a device in against its own secret store, keeping what the OIDC
/// token exchange hands over — the session and the storage refresh token —
/// and chooses the account's region if it has none.
///
/// The stub mints the session directly (`POST /stub/sessions`). The real
/// stack has no such route, so there the device runs the app's PKCE sign-in
/// through the mock identity provider's `/test/authorize`. The product's own
/// OIDC sign-in is plan R6; this is test plumbing until then.
pub(super) async fn device_signed_in(base: &str, secrets: &Arc<DeviceSecrets>) -> Arc<HostedSetup> {
    let stub = test_http()
        .post(format!("{base}/stub/sessions"))
        .send()
        .await
        .expect("reach the server");
    let minted: Minted = if stub.status().is_success() {
        stub.json().await.expect("a minted session")
    } else {
        let sub = ACCOUNT
            .try_with(Clone::clone)
            .expect("a real-stack scenario runs inside ACCOUNT.scope");
        oidc_sign_in(base, &sub).await
    };
    let setup = device(base, secrets);
    setup
        .adopt_session(&minted.token, &minted.storage_refresh_token)
        .await
        .expect("adopt the session");
    choose_region(&setup).await;
    setup
}

/// The first region the server lists, unless the account already chose one.
async fn choose_region(setup: &HostedSetup) {
    #[derive(serde::Deserialize)]
    struct Region {
        id: String,
    }
    let regions: Vec<Region> = test_http()
        .get(format!("{}/api/regions", setup.server_url()))
        .send()
        .await
        .expect("list regions")
        .json()
        .await
        .expect("regions");
    let token = setup.session().expect("session").token;
    let chosen = test_http()
        .put(format!("{}/api/account/region", setup.server_url()))
        .bearer_auth(token)
        .json(&serde_json::json!({ "region_id": regions[0].id }))
        .send()
        .await
        .expect("choose a region");
    assert!(
        chosen.status().is_success() || chosen.status() == reqwest::StatusCode::CONFLICT,
        "choose a region: {}",
        chosen.status()
    );
}

/// The app's sign-in, as `docs/Hosted test stack.md` in futo-notes-server
/// describes it: start at the API with a PKCE challenge, let the mock
/// issuer's `/test/authorize` sign `sub` in, follow the redirects with a
/// cookie jar to the app's redirect URI, and swap the one-time code.
async fn oidc_sign_in(api: &str, sub: &str) -> Minted {
    use base64::Engine as _;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let verifier = encode(&futo_notes_core::e2ee::generate_vault_key());
    let digest = futo_notes_core::hash::hash_sha256(&verifier);
    let digest = (0..digest.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digest[at..at + 2], 16).expect("hex"))
        .collect::<Vec<_>>();
    let challenge = encode(&digest);
    let state = encode(&futo_notes_core::e2ee::generate_vault_key());
    // The app's loopback listener would be here; the code is read off the
    // redirect and nothing ever connects to it.
    let redirect_uri = "http://127.0.0.1:1/callback";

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
                "{url} answered {}",
                response.status()
            );
            let location = response.headers()["location"].to_str().unwrap().to_owned();
            url.join(&location).expect("a redirect URL")
        }
    };

    let mut start = url::Url::parse(&format!("{api}/api/auth/oidc/start")).unwrap();
    start
        .query_pairs_mut()
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state);
    let mut authorize = follow(start).await;
    authorize.set_path("/test/authorize");
    authorize
        .query_pairs_mut()
        .append_pair("sub", sub)
        .append_pair("email", &format!("{sub}@example.test"))
        .append_pair("name", sub);
    let callback = follow(authorize).await;
    let back = follow(callback).await;
    let query: std::collections::HashMap<_, _> = back.query_pairs().into_owned().collect();
    assert_eq!(
        query.get("state"),
        Some(&state),
        "the app's state did not come back"
    );
    let code = query.get("code").expect("a one-time code");

    let minted = test_http()
        .post(format!("{api}/api/auth/oidc/token"))
        .json(&serde_json::json!({
            "code": code,
            "code_verifier": verifier,
            "device_name": "futo-notes-sync tests",
        }))
        .send()
        .await
        .expect("swap the code");
    assert!(minted.status().is_success(), "token: {}", minted.status());
    minted.json().await.expect("the session")
}
