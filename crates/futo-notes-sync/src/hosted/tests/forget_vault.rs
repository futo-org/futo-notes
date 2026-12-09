//! "Forget this vault" against a secret store that refuses: the order of the
//! deletes, and what the sign-in screen is told when a slot cannot be read.

use std::sync::{Arc, Mutex};

use super::temp_root;
use crate::hosted::{HostedSetup, VaultSecrets};
use crate::SyncSession;

/// A store holding a vault key and the account it belongs to, which can be
/// told to refuse reading or deleting the key.
#[derive(Default)]
struct Store {
    key: Mutex<Option<[u8; 32]>>,
    account: Mutex<Option<String>>,
    pending_recovery_key: Mutex<Option<String>>,
    refuse_key_read: bool,
    refuse_key_delete: bool,
}

impl VaultSecrets for Store {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        if self.refuse_key_read {
            return Err("the keychain refused".into());
        }
        Ok(*self.key.lock().unwrap())
    }
    fn set_vault_key(&self, key: &[u8; 32]) -> Result<(), String> {
        *self.key.lock().unwrap() = Some(*key);
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), String> {
        if self.refuse_key_delete {
            return Err("the keychain refused".into());
        }
        *self.key.lock().unwrap() = None;
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_session_token(&self, _token: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_session_token(&self) -> Result<(), String> {
        Ok(())
    }
    fn vault_account(&self) -> Result<Option<String>, String> {
        Ok(self.account.lock().unwrap().clone())
    }
    fn set_vault_account(&self, user_id: &str) -> Result<(), String> {
        *self.account.lock().unwrap() = Some(user_id.to_owned());
        Ok(())
    }
    fn delete_vault_account(&self) -> Result<(), String> {
        *self.account.lock().unwrap() = None;
        Ok(())
    }
    fn pending_recovery_key(&self) -> Result<Option<String>, String> {
        Ok(self.pending_recovery_key.lock().unwrap().clone())
    }
    fn set_pending_recovery_key(&self, pending: &str) -> Result<(), String> {
        *self.pending_recovery_key.lock().unwrap() = Some(pending.to_owned());
        Ok(())
    }
    fn delete_pending_recovery_key(&self) -> Result<(), String> {
        *self.pending_recovery_key.lock().unwrap() = None;
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), String> {
        Ok(())
    }
}

fn holding(store: Store) -> Arc<Store> {
    *store.key.lock().unwrap() = Some([3u8; 32]);
    *store.account.lock().unwrap() = Some("user-1".into());
    Arc::new(store)
}

/// Nothing listens on port 9: forgetting never needs the network.
fn setup(store: &Arc<Store>) -> HostedSetup {
    HostedSetup::at("http://127.0.0.1:9")
        .unwrap()
        .with_secrets(Arc::clone(store) as Arc<dyn VaultSecrets>)
}

/// A key whose delete is refused keeps the account that pins it: a key with
/// no owner would let a sign-in to any account adopt it.
#[tokio::test]
async fn a_refused_key_delete_keeps_the_account_that_pins_it() {
    let store = holding(Store {
        refuse_key_delete: true,
        ..Store::default()
    });
    let root = temp_root();

    assert!(setup(&store)
        .forget_vault(&SyncSession::new(), root.as_path())
        .await
        .is_err());
    let _ = std::fs::remove_dir_all(&root);
    assert!(store.key.lock().unwrap().is_some());
    assert_eq!(store.account.lock().unwrap().as_deref(), Some("user-1"));
}

/// A recovery key still to save goes with the vault key it opens: one left
/// behind would bring the save screen back on a device that no longer has a
/// vault.
#[tokio::test]
async fn forgetting_clears_the_key_and_its_account_and_leaves_the_notes() {
    let store = holding(Store::default());
    *store.pending_recovery_key.lock().unwrap() = Some("{}".into());
    let root = temp_root();
    std::fs::write(root.as_path().join("grocery list.md"), "milk").unwrap();

    let setup = setup(&store);
    assert!(setup.holds_vault().await.unwrap());
    assert!(setup.has_unsaved_recovery_key().await.unwrap());
    setup
        .forget_vault(&SyncSession::new(), root.as_path())
        .await
        .unwrap();
    assert!(!setup.holds_vault().await.unwrap());
    assert!(!setup.has_unsaved_recovery_key().await.unwrap());
    assert_eq!(store.account.lock().unwrap().as_deref(), None);
    assert_eq!(
        std::fs::read_to_string(root.as_path().join("grocery list.md")).unwrap(),
        "milk"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The sign-in screen offers Forget whenever it cannot tell: forgetting only
/// deletes, so it is the way out of a store that cannot read its own entry.
#[tokio::test]
async fn a_slot_the_store_cannot_read_counts_as_held() {
    let store = Arc::new(Store {
        refuse_key_read: true,
        ..Store::default()
    });
    assert!(setup(&store).holds_vault().await.unwrap());
}
