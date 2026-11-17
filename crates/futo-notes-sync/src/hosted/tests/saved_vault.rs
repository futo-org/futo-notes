//! Whether this device has a hosted vault to resume: a local read.

use std::sync::Arc;

use super::TestSecrets;
use crate::hosted::{HostedError, HostedSetup, VaultSecrets};

/// What a shell asks at a cold start, before it has a network or a reason to
/// use one: is this vault hosted and already unlocked? All three secrets or
/// nothing — a token without a key cannot decrypt, a key without a token cannot
/// authenticate, and without the storage refresh token no note can move.
///
/// The proof that it is local is the address: nothing listens on port 9, so a
/// read that reached the network would answer `Network` instead of `true`.
#[tokio::test]
async fn a_saved_vault_is_all_three_secrets_and_is_read_without_the_network() {
    let secrets = Arc::new(TestSecrets::default());
    let setup = HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(&secrets) as Arc<dyn VaultSecrets>);

    assert!(
        !setup.has_saved_vault().await.unwrap(),
        "a device that has never been set up reported a saved vault"
    );

    secrets.set_vault_key(&[7u8; 32]).unwrap();
    assert!(
        !setup.has_saved_vault().await.unwrap(),
        "a vault key with no session token is not a vault this device can resume"
    );

    secrets.delete_vault_key().unwrap();
    secrets.set_session_token("live").unwrap();
    assert!(
        !setup.has_saved_vault().await.unwrap(),
        "a session token with no vault key is not a vault this device can resume"
    );

    secrets.set_vault_key(&[7u8; 32]).unwrap();
    assert!(
        !setup.has_saved_vault().await.unwrap(),
        "with no storage refresh token no blob can move, so there is nothing to resume"
    );

    secrets.set_storage_refresh_token("refresh").unwrap();
    assert!(
        setup.has_saved_vault().await.unwrap(),
        "a device holding all three secrets did not recognize its own hosted vault"
    );

    secrets.delete_storage_refresh_token().unwrap();
    secrets.delete_session_token().unwrap();
    secrets.set_storage_refresh_token("refresh").unwrap();
    assert!(
        !setup.has_saved_vault().await.unwrap(),
        "a refresh token with no session token is not a session to resume"
    );
}

/// A setup built only to probe has nowhere to have kept a secret, and says so
/// rather than answering "no vault" — which a shell would read as "this person
/// never set up hosted sync" and act on.
#[tokio::test]
async fn a_saved_vault_cannot_be_read_without_a_secret_store() {
    let setup = HostedSetup::at("http://127.0.0.1:9").unwrap();
    assert!(matches!(
        setup.has_saved_vault().await.unwrap_err(),
        HostedError::SecretStore(_)
    ));
}
