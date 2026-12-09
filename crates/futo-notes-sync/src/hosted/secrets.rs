//! What this device keeps after a hosted setup finishes, and where.
//!
//! Three secrets survive the wizard: the 32-byte vault key, the session token,
//! and the rotating storage refresh token the regional hosted service hands
//! out at sign-in, with the region endpoint beside it. Two live only for a
//! while: the sign-in in progress, while the browser is open, and a recovery
//! key this device issued, until the person confirms saving it. One flag
//! outlives a sign-out on purpose: that the next sign-in must ask for
//! credentials. There is no vault password, and a recovery key is never kept
//! after it is confirmed, so a device set up by recovery key, by a paired
//! device or by creating the vault is indistinguishable afterwards.
//!
//! The engine names the secrets; the shell says where they live. Secret
//! Service / Keychain / Credential Manager on desktop, the iOS Keychain, and
//! Android's `SecureStore` are three different APIs, and each is already scoped
//! per notes root by the shell that owns it — so this trait takes no root.
//!
//! One secret the engine names but never writes: the self-hosted sync
//! password. It belongs to the other way of syncing, and the two are exclusive
//! — see [`VaultSecrets::delete_sync_password`].

use std::sync::{Mutex, MutexGuard, PoisonError};

use futo_notes_core::e2ee::KEY_BYTES;

/// Held around every read-then-write of the tokens and the sign-in in
/// progress, in this process. A secret store is a set of independent entries,
/// so "replace the refresh token only if it is still the one I presented" is
/// two calls; without this, a sign-in keeping a new session between a storage
/// exchange's read and its write would have that exchange put the old chain's
/// replacement over the new session's token.
pub(crate) fn secret_writes() -> MutexGuard<'static, ()> {
    static WRITES: Mutex<()> = Mutex::new(());
    WRITES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One vault's hosted secrets in the OS secret store.
///
/// Implementations are scoped to a single notes root, so two vaults on one
/// machine never read each other's key. Every method is synchronous and may
/// block (a keyring call can reach D-Bus); the engine calls them off the async
/// runtime.
///
/// A missing entry is `Ok(None)`, never an error: a device that has not been
/// set up is the ordinary case. Deleting something that is not there succeeds.
pub trait VaultSecrets: Send + Sync + 'static {
    fn vault_key(&self) -> Result<Option<[u8; KEY_BYTES]>, String>;
    fn set_vault_key(&self, key: &[u8; KEY_BYTES]) -> Result<(), String>;
    fn delete_vault_key(&self) -> Result<(), String>;

    fn session_token(&self) -> Result<Option<String>, String>;
    fn set_session_token(&self, token: &str) -> Result<(), String>;
    fn delete_session_token(&self) -> Result<(), String>;

    /// The storage refresh token: what buys this device a 24-hour access
    /// token for its region's storage service. It **rotates on every
    /// exchange**, so `set_storage_refresh_token` overwrites in place and must
    /// be durable when it returns: the engine writes the replacement here
    /// before it uses the access token that came with it, and a write that
    /// only reaches disk later can leave the device holding a spent token.
    ///
    /// The defaults keep and return nothing, for shells that do not store it
    /// yet; such a device never reports a saved hosted vault.
    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_storage_refresh_token(&self, _token: &str) -> Result<(), String> {
        Err("this build cannot keep a storage refresh token".into())
    }
    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        Ok(())
    }

    /// The base URL of this account's region's storage service, as the last
    /// token exchange named it. Kept beside the refresh token and forgotten
    /// with it.
    fn region_endpoint(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_region_endpoint(&self, _endpoint: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_region_endpoint(&self) -> Result<(), String> {
        Ok(())
    }

    /// The FUTO account the vault key belongs to (its user id), kept beside
    /// the key. A sign-in to any other account is refused while the key is
    /// held, so a device can never sync one account's notes with another
    /// account's key.
    ///
    /// The defaults keep nothing; such a device cannot keep a vault key.
    fn vault_account(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_vault_account(&self, _user_id: &str) -> Result<(), String> {
        Err("this build cannot keep which account a vault key belongs to".into())
    }
    fn delete_vault_account(&self) -> Result<(), String> {
        Ok(())
    }

    /// The sign-in this device started and has not finished: the PKCE
    /// verifier, the `state` and the redirect address, as one opaque string
    /// the engine wrote. Kept here, not in memory, because a phone often
    /// kills the app while the browser is in front, and the redirect then
    /// lands in a new process that has to finish what the old one began.
    /// The verifier is a credential for as long as the browser holds the
    /// matching code, so it belongs in the OS secret store.
    ///
    /// The defaults keep nothing, for shells that do not store it yet; such a
    /// device cannot begin a sign-in.
    fn pending_sign_in(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_pending_sign_in(&self, _pending: &str) -> Result<(), String> {
        Err("this build cannot keep a sign-in in progress".into())
    }
    fn delete_pending_sign_in(&self) -> Result<(), String> {
        Ok(())
    }

    /// A recovery key this device issued — creating the vault, or "New
    /// recovery key" — that the person has not yet confirmed saving, as one
    /// opaque string the engine wrote. Lives beside the vault key, in the same
    /// store: while it is here, the save screen comes back on every launch.
    /// It adds nothing for someone who can read this store, which already
    /// holds the vault key itself.
    ///
    /// The default `set_` refuses, so a shell that does not store it yet
    /// fails `create_vault` before anything is written instead of losing the
    /// only copy of the key.
    fn pending_recovery_key(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_pending_recovery_key(&self, _pending: &str) -> Result<(), String> {
        Err("this build cannot keep a recovery key to save".into())
    }
    fn delete_pending_recovery_key(&self) -> Result<(), String> {
        Ok(())
    }

    /// Whether the next sign-in must ask for credentials (`prompt=login`)
    /// because the person signed out here. Signing out of the app does not
    /// reliably end the identity provider's session in the browser, so
    /// without this the next "Sign in with FUTO" would go straight back into
    /// the account just left. Not a secret, but it lives beside the hosted
    /// secrets and, unlike them, survives the sign-out that sets it; a
    /// finished sign-in clears it.
    ///
    /// The defaults keep nothing; such a device never asks for credentials
    /// on its own.
    fn fresh_sign_in(&self) -> Result<bool, String> {
        Ok(false)
    }
    fn set_fresh_sign_in(&self, _due: bool) -> Result<(), String> {
        Ok(())
    }

    /// Forget the self-hosted sync password, if this device is keeping one.
    ///
    /// The one secret here that hosted sync does not own. A device syncs
    /// against the FUTO service or against someone's own server, never both,
    /// and the stored password is what reconnects to the latter — on every
    /// shell it is app-global rather than per-vault, so its mere presence
    /// cannot say which kind of vault this is. Every shell resolves that
    /// ambiguity the same way, by trying the password first, which on a device
    /// that had moved to hosted sync meant reconnecting to the abandoned
    /// self-hosted server at every launch and never resuming the hosted
    /// session at all (device QA, 2026-09-16; Justin's call the same day).
    ///
    /// So exactly one sync credential exists at a time, and whichever mode was
    /// set up last wins: [`crate::HostedSetup::connect_sync`] clears the
    /// password, while setting up self-hosted sync leaves the hosted secrets
    /// to the sign-out that owns them and the password branch takes it from
    /// there. "Is there a password?" is then a correct answer to "which mode
    /// is this device in?" rather than a guess.
    ///
    /// Idempotent, like the other deletes: a device that never had one
    /// succeeds.
    fn delete_sync_password(&self) -> Result<(), String>;
}
