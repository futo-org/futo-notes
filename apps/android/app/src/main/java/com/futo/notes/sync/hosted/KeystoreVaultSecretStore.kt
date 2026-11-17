package com.futo.notes.sync.hosted

import com.futo.notes.SecretWriteException
import com.futo.notes.SecureStore
import uniffi.futo_notes_ffi.SecretStoreException
import uniffi.futo_notes_ffi.VaultSecretStore

/**
 * Where this device keeps its hosted secrets — the vault key, the session
 * token, the rotating storage refresh token, the sign-in in progress and the
 * vault's account: the Keystore-backed [SecureStore], scoped to one notes root.
 *
 * The engine names the secrets and decides when to read or write them (ADR
 * 0003, decision 4); this only says where they live. The vault password is
 * never among them — a device set up by password and one set up by a recovery
 * key are indistinguishable afterwards, and neither is asked for anything
 * again.
 *
 * A missing entry is `null`, never an error, because a device that has not been
 * set up is the ordinary case. A refusal to *keep* a secret is an error,
 * because the alternative is a device that looks set up and is not — so every
 * write is a `commit()` that raises when it did not reach disk. UniFFI calls
 * these on Tokio workers, so nothing here touches UI.
 *
 * [deleteSyncPassword] is the odd one out, and the one entry here that is not
 * scoped to [notesRoot]: the self-hosted sync password is app-global. The
 * engine clears it the moment a hosted session starts, so this device is never
 * holding both credentials and [com.futo.notes.SyncManager.restoreSession]
 * cannot mistake a stale password for "this is a self-hosted vault". Mirrors
 * iOS `KeychainVaultSecretStore`. → docs/spec/sync.md
 */
class KeystoreVaultSecretStore(
    private val secure: SecureStore,
    private val notesRoot: String,
) : VaultSecretStore {

    override fun vaultKey(): ByteArray? = secure.loadVaultKey(notesRoot)

    override fun setVaultKey(key: ByteArray) = refusal {
        secure.storeVaultKey(notesRoot, key)
        if (secure.loadVaultKey(notesRoot) == null) {
            throw SecretWriteException("the Keystore did not keep the vault key")
        }
    }

    override fun deleteVaultKey() = refusal { secure.clearVaultKey(notesRoot) }

    override fun sessionToken(): String? = secure.loadSessionToken(notesRoot)

    override fun setSessionToken(token: String) = refusal {
        secure.storeSessionToken(notesRoot, token)
    }

    override fun deleteSessionToken() = refusal { secure.clearSessionToken(notesRoot) }

    // The storage refresh token rotates on every exchange, and the engine
    // writes the new one before it uses the access token that came with it, so
    // this write returning is the promise that it reached disk (`commit()`).

    override fun storageRefreshToken(): String? = read { secure.loadKept(REFRESH, notesRoot) }

    override fun setStorageRefreshToken(token: String) = refusal {
        secure.storeKept(REFRESH, notesRoot, token)
    }

    override fun deleteStorageRefreshToken() = refusal { secure.clearKept(REFRESH, notesRoot) }

    override fun vaultAccount(): String? = read { secure.loadKept(ACCOUNT, notesRoot) }

    override fun setVaultAccount(userId: String) = refusal {
        secure.storeKept(ACCOUNT, notesRoot, userId)
    }

    override fun deleteVaultAccount() = refusal { secure.clearKept(ACCOUNT, notesRoot) }

    override fun pendingSignIn(): String? = read { secure.loadKept(PENDING, notesRoot) }

    override fun setPendingSignIn(pending: String) = refusal {
        secure.storeKept(PENDING, notesRoot, pending)
    }

    override fun deletePendingSignIn() = refusal { secure.clearKept(PENDING, notesRoot) }

    override fun deleteSyncPassword() = refusal { secure.clearPassword() }

    /** One variant for every way the store can say no: there is one thing to do about any of them. */
    private inline fun refusal(work: () -> Unit) {
        try {
            work()
        } catch (e: SecretWriteException) {
            throw SecretStoreException.Refused(e.message ?: "the Keystore refused")
        }
    }

    private inline fun read(work: () -> String?): String? = try {
        work()
    } catch (e: SecretWriteException) {
        throw SecretStoreException.Refused(e.message ?: "the Keystore refused")
    }

    private companion object {
        val REFRESH = SecureStore.KeptSecret.STORAGE_REFRESH_TOKEN
        val ACCOUNT = SecureStore.KeptSecret.VAULT_ACCOUNT
        val PENDING = SecureStore.KeptSecret.PENDING_SIGN_IN
    }
}
