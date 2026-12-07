//! A device that kept its secrets in a keyring before this version, first
//! launched with none running, against a device that never had one.

use super::keyring_away::Switchable;
use super::*;
use crate::sync::password_store::HostedSlot;

/// A hosted vault's secrets over `keyring` and an empty file, `connected`
/// answering whether the vault holds a live sync checkpoint.
fn hosted_vault(
    keyring: std::sync::Arc<Switchable>,
    connected: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> KeyringVaultSecrets {
    KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(DeviceStore {
            keyring,
            file: MemStore::default(),
            os_store_present: absent,
            vault_connected: Box::new(move || {
                Ok(connected.load(std::sync::atomic::Ordering::SeqCst))
            }),
        }),
    }
}

#[test]
fn an_upgrade_launched_without_its_keyring_reads_a_connected_hosted_vault_as_out_of_reach() {
    // An earlier version kept this hosted vault's key and owner in the
    // keyring, and wrote nothing to the fallback file (it had none). This
    // version's first launch finds no Secret Service: the file has no
    // "keyring in use" marker, but the vault is connected, so its secrets
    // are somewhere. "Nothing here" would let a sign-in to another account
    // pass the account check; it must be an error, as before this version.
    let keyring = Switchable::new();
    let account = |slot: HostedSlot| slot.account("https://hosted.example", Path::new("/vault"));
    keyring
        .set(&account(HostedSlot::VaultKey), &"07".repeat(32))
        .unwrap();
    keyring
        .set(&account(HostedSlot::VaultAccount), "account-1")
        .unwrap();
    keyring.set_up(false);

    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let secrets = hosted_vault(keyring, connected);
    assert!(secrets.vault_key().is_err());
    assert!(secrets.vault_account().is_err());
}

#[test]
fn a_device_that_never_had_a_keyring_keeps_using_the_file_once_its_vault_connects() {
    // No Secret Service, ever. Before the first connect the vault has no
    // checkpoint and the secrets read as absent; the sign-in writes them to
    // the file. Once the vault is connected, a secret it never wrote (no
    // sign-in in progress) still reads as absent: the file is this device's
    // store, not a sign of an upgrade.
    let keyring = Switchable::new();
    keyring.set_up(false);
    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let secrets = hosted_vault(keyring, connected.clone());

    assert_eq!(secrets.vault_key().unwrap(), None);
    secrets.set_vault_key(&[7u8; 32]).unwrap();
    secrets.set_vault_account("account-1").unwrap();
    connected.store(true, std::sync::atomic::Ordering::SeqCst);

    assert_eq!(secrets.vault_key().unwrap(), Some([7u8; 32]));
    assert_eq!(secrets.pending_sign_in().unwrap(), None);
}

#[test]
fn a_sign_in_begun_on_an_upgraded_vault_does_not_clear_the_account_check() {
    // The upgraded, connected vault from above: a sign-in begins (its pending
    // state goes to the file, having no keyring) and another vault on this
    // device keeps a secret in the file. Neither is this vault's key, so when
    // the browser returns the key and its owner still read as out of reach.
    let keyring = Switchable::new();
    keyring.set_up(false);
    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let file = std::sync::Arc::new(MemStore::default());
    let vault = |root: &str| KeyringVaultSecrets {
        root: root.into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(DeviceStore {
            keyring: keyring.clone(),
            file: file.clone(),
            os_store_present: absent,
            vault_connected: {
                let connected = connected.clone();
                Box::new(move || Ok(connected.load(std::sync::atomic::Ordering::SeqCst)))
            },
        }),
    };
    let this_vault = vault("/vault");
    vault("/other-vault").set_vault_key(&[9u8; 32]).unwrap();
    this_vault.set_pending_sign_in("{pending}").unwrap();

    assert!(this_vault.vault_key().is_err());
    assert!(this_vault.vault_account().is_err());
}

#[test]
fn a_keyring_less_device_that_forgot_its_self_hosted_password_can_still_sign_in_to_hosted() {
    // No keyring, ever: the vault connected to a self-hosted server (its
    // password in the file), then Forget password left only that password's
    // tombstone. The vault is still connected; its hosted secrets were never
    // anywhere, so a first hosted sign-in must read them as absent.
    let keyring = Switchable::new();
    keyring.set_up(false);
    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let file = std::sync::Arc::new(MemStore::default());
    let store = DeviceStore {
        keyring,
        file: file.clone(),
        os_store_present: absent,
        vault_connected: Box::new(move || Ok(connected.load(std::sync::atomic::Ordering::SeqCst))),
    };
    let root = Path::new("/vault");
    set_impl(&store, root, "self-hosted-password").unwrap();
    delete_impl(&store, root).unwrap();
    // A launch retries the delete (its session-token half failed): the
    // record that the file held the password must survive it.
    delete_impl(&store, root).unwrap();

    let secrets = KeyringVaultSecrets {
        root: root.into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(store),
    };
    assert_eq!(secrets.vault_key().unwrap(), None);
    assert_eq!(secrets.vault_account().unwrap(), None);
}

#[test]
fn a_vault_whose_checkpoint_cannot_be_inspected_reads_as_out_of_reach() {
    // The vault folder cannot be searched, so whether it is connected is
    // unknown: with no keyring to ask, a hosted lookup is an error, not
    // "nothing there".
    let keyring = Switchable::new();
    keyring.set_up(false);
    let secrets = KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(DeviceStore {
            keyring,
            file: MemStore::default(),
            os_store_present: absent,
            vault_connected: Box::new(|| Err("permission denied".to_owned())),
        }),
    };
    assert!(secrets.vault_key().is_err());
}

#[test]
fn a_delete_of_a_password_the_file_never_held_is_no_evidence() {
    // The upgraded, connected vault: launch retries a self-hosted password
    // delete with no keyring, leaving a tombstone for later. The file never
    // held that password, so the hosted key still reads as out of reach.
    let keyring = Switchable::new();
    keyring.set_up(false);
    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let file = std::sync::Arc::new(MemStore::default());
    let store = DeviceStore {
        keyring,
        file: file.clone(),
        os_store_present: absent,
        vault_connected: Box::new(move || Ok(connected.load(std::sync::atomic::Ordering::SeqCst))),
    };
    let root = Path::new("/vault");
    delete_impl(&store, root).unwrap();

    let secrets = KeyringVaultSecrets {
        root: root.into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(store),
    };
    assert!(secrets.vault_key().is_err());
}
