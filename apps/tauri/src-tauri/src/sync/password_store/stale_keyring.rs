//! The bridge between the debug-only QA memory store and the keyring: a QA
//! process that changes a vault's secrets marks the keyring's entries stale,
//! and the keyring deletes them before its next access to that vault.

use std::io::Write as _;
use std::path::Path;

use super::{delete_impl, session_token_delete_impl, Access, HostedSlot, SecretStore};

/// Left in a vault root by a QA process (the debug-only memory store) that
/// changed that vault's secrets. Its connect, sign-out or forget also changed
/// the vault's files — another server's URL, a cleared deletion marker — while
/// the keyring kept the old entries, so they no longer belong to this vault.
/// The next keyring-backed process deletes them before it reads any. Holds no
/// secret: one line per hosted server whose entries the QA process changed,
/// since a hosted entry's account names its server and nothing else can.
const STALE_KEYRING_MARKER: &str = ".qa-stale-keyring";

/// A QA store marks the keyring stale before its first change to a vault's
/// secrets; the keyring discards a vault's entries while that mark is there.
/// `hosted_server` is the server a hosted access is for, `None` for the
/// self-hosted password and session token.
pub(super) fn resolve_store<'s>(
    qa: Option<&'s dyn SecretStore>,
    keyring: &'s dyn SecretStore,
    root: &Path,
    access: Access,
    hosted_server: Option<&str>,
) -> Result<&'s dyn SecretStore, String> {
    let marker = root.join(STALE_KEYRING_MARKER);
    if let Some(qa) = qa {
        if access == Access::Write {
            mark_stale(&marker, hosted_server)
                .map_err(|e| format!("could not mark the keyring stale: {e}"))?;
        }
        return Ok(qa);
    }
    let servers = match std::fs::read_to_string(&marker) {
        Ok(servers) => servers,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(keyring),
        Err(e) => return Err(format!("could not read the stale-keyring mark: {e}")),
    };
    delete_impl(keyring, root)?;
    session_token_delete_impl(keyring, root)?;
    for server in servers.lines().filter(|line| !line.is_empty()) {
        for slot in HostedSlot::ALL {
            keyring.delete(&slot.account(server, root))?;
        }
    }
    match std::fs::remove_file(&marker) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("could not clear the stale-keyring mark: {e}")),
    }
    Ok(keyring)
}

/// Leaves the mark, naming `hosted_server` in it once.
fn mark_stale(marker: &Path, hosted_server: Option<&str>) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(marker)?;
    let Some(server) = hosted_server else {
        return Ok(());
    };
    let named = std::fs::read_to_string(marker)?;
    if named.lines().any(|line| line == server) {
        return Ok(());
    }
    writeln!(file, "{server}")
}

#[cfg(test)]
mod tests {
    use super::super::qa_store::MemoryStore as MemStore;
    use super::super::*;
    use super::*;

    const SERVER_A: &str = "https://a.example";

    /// A fresh, empty vault root under the system temp dir.
    fn temp_vault(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "futo-notes-password-store-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn hosted_session(store: &dyn SecretStore, root: &Path) -> Option<String> {
        store
            .get(&HostedSlot::Session.account(SERVER_A, root))
            .unwrap()
    }

    /// The keyring as an ordinary launch finds it: this vault saved against
    /// self-hosted server A, and signed in to hosted server A.
    fn keyring_saved_for_server_a(root: &Path) -> MemStore {
        let keyring = MemStore::default();
        set_impl(&keyring, root, "server-a-password").unwrap();
        session_token_set_impl(&keyring, root, "server-a-token").unwrap();
        keyring
            .set(&HostedSlot::Session.account(SERVER_A, root), "hosted-a")
            .unwrap();
        keyring
    }

    #[test]
    fn a_qa_connect_leaves_no_old_server_credential_for_the_next_ordinary_launch() {
        // A QA process connects the vault to server B: the vault's files now name
        // B, while the keyring still holds A's password and token. The next
        // ordinary launch must not hand A's credentials to B.
        let root = temp_vault("qa-connect");
        let keyring = keyring_saved_for_server_a(&root);
        let qa = MemStore::default();

        let store = resolve_store(Some(&qa), &keyring, &root, Access::Write, None).unwrap();
        set_impl(store, &root, "server-b-password").unwrap();
        session_token_set_impl(store, &root, "server-b-token").unwrap();

        let store = resolve_store(None, &keyring, &root, Access::Read, None).unwrap();
        assert_eq!(session_token_get_impl(store, &root).unwrap(), None);
        assert_eq!(get_impl(store, &root).unwrap(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_qa_forget_stays_forgotten_on_the_next_ordinary_launch() {
        // A QA boot retries a pending keyring deletion against its empty memory
        // store and then clears the vault's deletion marker; the credential the
        // user asked to forget must not come back on the next ordinary launch.
        let root = temp_vault("qa-forget");
        let keyring = keyring_saved_for_server_a(&root);
        let qa = MemStore::default();

        let store = resolve_store(Some(&qa), &keyring, &root, Access::Write, None).unwrap();
        delete_impl(store, &root).unwrap();
        session_token_delete_impl(store, &root).unwrap();

        let store = resolve_store(None, &keyring, &root, Access::Read, None).unwrap();
        assert_eq!(get_impl(store, &root).unwrap(), None);
        assert_eq!(session_token_get_impl(store, &root).unwrap(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_qa_hosted_sign_out_stays_signed_out_on_the_next_ordinary_launch() {
        // A hosted entry's account names its server, so the mark has to as
        // well: the next ordinary launch reaches it through the self-hosted
        // commands first, which know no server.
        let root = temp_vault("qa-hosted");
        let keyring = keyring_saved_for_server_a(&root);
        let qa = MemStore::default();

        let store =
            resolve_store(Some(&qa), &keyring, &root, Access::Write, Some(SERVER_A)).unwrap();
        store
            .delete(&HostedSlot::Session.account(SERVER_A, &root))
            .unwrap();
        resolve_store(Some(&qa), &keyring, &root, Access::Write, Some(SERVER_A)).unwrap();

        resolve_store(None, &keyring, &root, Access::Read, None).unwrap();
        assert_eq!(hosted_session(&keyring, &root), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_qa_launch_that_changes_nothing_keeps_the_keyring_entries() {
        // Reading from the memory store is no reason to forget what an ordinary
        // launch saved, and once a stale keyring is cleared it stays usable.
        let root = temp_vault("qa-read");
        let keyring = keyring_saved_for_server_a(&root);
        let qa = MemStore::default();

        let store =
            resolve_store(Some(&qa), &keyring, &root, Access::Read, Some(SERVER_A)).unwrap();
        assert_eq!(get_impl(store, &root).unwrap(), None);

        let store = resolve_store(None, &keyring, &root, Access::Read, None).unwrap();
        assert_eq!(
            get_impl(store, &root).unwrap(),
            Some("server-a-password".to_owned())
        );
        assert_eq!(hosted_session(store, &root), Some("hosted-a".to_owned()));
        assert!(!root.join(STALE_KEYRING_MARKER).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
