//! A sign-in in progress: which redirect may finish it, and when it is gone.

use std::sync::Arc;

use super::TestSecrets;
use crate::hosted::{app_redirect_uri, HostedError, HostedSetup, VaultSecrets};

/// The `state` a sign-in URL carries.
fn state_of(url: &str) -> String {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .expect("a state")
}

/// A sign-in in progress is bound to the server it began on: the same
/// redirect handed to a setup pointed elsewhere is refused before anything
/// is sent (nothing listens on either port), and the sign-in is kept.
#[tokio::test]
async fn a_sign_in_completes_only_against_the_server_it_began_on() {
    let secrets = Arc::new(TestSecrets::default());
    let began = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    let url = began
        .begin_sign_in(&app_redirect_uri(false), false)
        .await
        .unwrap();
    let redirect = format!("tech.futo.notes:/sign-in?code=c&state={}", state_of(&url));

    let elsewhere = HostedSetup::at("http://127.0.0.1:10")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    assert_eq!(
        elsewhere
            .complete_sign_in(&redirect, "phone")
            .await
            .unwrap_err(),
        HostedError::SignInMismatch
    );
    assert!(secrets.pending_sign_in().unwrap().is_some());
}

/// A sign-in left in progress past the API's own login window is gone, and
/// says so rather than spending a request on a code that cannot work.
#[tokio::test]
async fn a_stale_sign_in_in_progress_has_expired() {
    let secrets = Arc::new(TestSecrets::default());
    let setup = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    let url = setup
        .begin_sign_in(&app_redirect_uri(false), false)
        .await
        .unwrap();
    let mut kept: serde_json::Value =
        serde_json::from_str(&secrets.pending_sign_in().unwrap().unwrap()).unwrap();
    kept["created_at"] = serde_json::json!(kept["created_at"].as_i64().unwrap() - 16 * 60);
    secrets.set_pending_sign_in(&kept.to_string()).unwrap();

    let redirect = format!("tech.futo.notes:/sign-in?code=c&state={}", state_of(&url));
    assert_eq!(
        setup
            .complete_sign_in(&redirect, "phone")
            .await
            .unwrap_err(),
        HostedError::SignInExpired
    );
    assert!(secrets.pending_sign_in().unwrap().is_none());
}

/// Beginning again replaces the sign-in in progress, and the earlier
/// browser's redirect no longer completes anything — nor ends the new one.
#[tokio::test]
async fn beginning_again_leaves_only_the_newest_sign_in() {
    let secrets = Arc::new(TestSecrets::default());
    let setup = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    let first = setup
        .begin_sign_in(&app_redirect_uri(false), false)
        .await
        .unwrap();
    let second = setup
        .begin_sign_in(&app_redirect_uri(false), false)
        .await
        .unwrap();
    assert_ne!(state_of(&first), state_of(&second));

    let stale = format!(
        "tech.futo.notes:/sign-in?error=access_denied&state={}",
        state_of(&first)
    );
    assert_eq!(
        setup.complete_sign_in(&stale, "phone").await.unwrap_err(),
        HostedError::SignInMismatch
    );
    assert!(secrets
        .pending_sign_in()
        .unwrap()
        .unwrap()
        .contains(&state_of(&second)));
}

/// A desktop that restarts while the browser is open listens again where the
/// sign-in asked to come back — but only for a sign-in this server began and
/// the browser can still finish.
#[tokio::test]
async fn the_pending_redirect_is_offered_while_it_can_still_be_finished() {
    let secrets = Arc::new(TestSecrets::default());
    let setup = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    assert_eq!(setup.pending_sign_in_redirect().await.unwrap(), None);

    let loopback = crate::hosted::loopback_redirect_uri(49152);
    setup.begin_sign_in(&loopback, false).await.unwrap();
    assert_eq!(
        setup.pending_sign_in_redirect().await.unwrap(),
        Some(loopback.clone())
    );

    let elsewhere = HostedSetup::at("http://127.0.0.1:10")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    assert_eq!(elsewhere.pending_sign_in_redirect().await.unwrap(), None);

    let mut kept: serde_json::Value =
        serde_json::from_str(&secrets.pending_sign_in().unwrap().unwrap()).unwrap();
    kept["created_at"] = serde_json::json!(kept["created_at"].as_i64().unwrap() - 16 * 60);
    secrets.set_pending_sign_in(&kept.to_string()).unwrap();
    assert_eq!(setup.pending_sign_in_redirect().await.unwrap(), None);
}

fn prompts_for_login(url: &str) -> bool {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .any(|(name, value)| name == "prompt" && value == "login")
}

/// Signing out (or forgetting the vault) leaves one thing behind on purpose:
/// that the next sign-in asks the provider for credentials. Nothing listens on
/// port 9, so the server's half of the sign-out is the best-effort it is.
#[tokio::test]
async fn signing_out_makes_the_next_sign_in_ask_for_credentials() {
    for forget in [false, true] {
        let secrets = Arc::new(TestSecrets::default());
        let setup = HostedSetup::at("http://127.0.0.1:9")
            .unwrap()
            .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
        let url = setup
            .begin_sign_in(&app_redirect_uri(false), false)
            .await
            .unwrap();
        assert!(!prompts_for_login(&url), "{url}");

        let root = super::temp_root();
        let sync = crate::SyncSession::new();
        if forget {
            setup.forget_vault(&sync, &root).await.unwrap();
        } else {
            setup.sign_out(&sync, &root).await.unwrap();
        }
        assert!(secrets.fresh_sign_in().unwrap());
        let url = setup
            .begin_sign_in(&app_redirect_uri(false), true)
            .await
            .unwrap();
        assert!(prompts_for_login(&url), "{url}");
        assert!(url.contains("reauthenticate=true"), "{url}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A sign-in that ends without a session leaves the flag where it was: the
/// person has still not got past the provider's credentials prompt.
#[tokio::test]
async fn only_a_completed_sign_in_stops_asking_for_credentials() {
    let secrets = Arc::new(TestSecrets::default());
    secrets.set_fresh_sign_in(true).unwrap();
    let setup = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);
    let url = setup
        .begin_sign_in(&app_redirect_uri(false), false)
        .await
        .unwrap();
    let refused = format!(
        "tech.futo.notes:/sign-in?error=access_denied&state={}",
        state_of(&url)
    );
    assert!(setup.complete_sign_in(&refused, "phone").await.is_err());
    assert!(secrets.fresh_sign_in().unwrap());
    setup.cancel_sign_in().await.unwrap();
    assert!(secrets.fresh_sign_in().unwrap());
}
