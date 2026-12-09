package com.futo.notes.sync.hosted

import com.futo.notes.BuildConfig
import com.futo.notes.SecretWriteException
import com.futo.notes.SecureStore
import uniffi.futo_notes_ffi.HostedSetupClient
import uniffi.futo_notes_ffi.SecretStoreException
import uniffi.futo_notes_ffi.VaultSecretStore
import uniffi.futo_notes_ffi.hostedServerUrl

/**
 * Where this device keeps its hosted secrets — the vault key, the session
 * token, the rotating storage refresh token, the sign-in in progress, the
 * vault's account and a recovery key not yet confirmed saved: the
 * Keystore-backed [SecureStore], scoped to one notes root and the hosted
 * server that issued them ([SecureStore.hostedKey]).
 *
 * The engine names the secrets and decides when to read or write them (ADR
 * 0003, decision 4); this only says where they live. The pending recovery key
 * is the engine's own JSON, kept as an opaque string under the same Keystore
 * key as the vault key, and never logged; the engine's `forget_everything`
 * deletes it with the rest.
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
    /** The hosted server these secrets belong to; see [hostedSetupForVault]. */
    private val server: String,
) : VaultSecretStore {

    override fun vaultKey(): ByteArray? = read { secure.loadHosted(VAULT_KEY, server, notesRoot) }

    override fun setVaultKey(key: ByteArray) = write {
        secure.storeHosted(VAULT_KEY, server, notesRoot, key)
        if (secure.loadHosted(VAULT_KEY, server, notesRoot) == null) {
            throw SecretWriteException("the Keystore did not keep the vault key")
        }
    }

    override fun deleteVaultKey() = write { secure.clearHosted(VAULT_KEY, server, notesRoot) }

    override fun sessionToken(): String? = readString(SESSION)

    override fun setSessionToken(token: String) = writeString(SESSION, token)

    override fun deleteSessionToken() = write { secure.clearHosted(SESSION, server, notesRoot) }

    // The storage refresh token rotates on every exchange, and the engine
    // writes the new one before it uses the access token that came with it, so
    // this write returning is the promise that it reached disk (`commit()`).

    override fun storageRefreshToken(): String? = readString(REFRESH)

    override fun setStorageRefreshToken(token: String) = writeString(REFRESH, token)

    override fun deleteStorageRefreshToken() = write { secure.clearHosted(REFRESH, server, notesRoot) }

    override fun vaultAccount(): String? = readString(ACCOUNT)

    override fun setVaultAccount(userId: String) = writeString(ACCOUNT, userId)

    override fun deleteVaultAccount() = write { secure.clearHosted(ACCOUNT, server, notesRoot) }

    override fun pendingSignIn(): String? = readString(PENDING)

    override fun setPendingSignIn(pending: String) = writeString(PENDING, pending)

    override fun deletePendingSignIn() = write { secure.clearHosted(PENDING, server, notesRoot) }

    override fun freshSignIn(): Boolean = readString(FRESH) != null

    override fun setFreshSignIn(due: Boolean) =
        if (due) writeString(FRESH, "1") else write { secure.clearHosted(FRESH, server, notesRoot) }

    override fun pendingRecoveryKey(): String? = readString(PENDING_RECOVERY_KEY)

    override fun setPendingRecoveryKey(pending: String) = write {
        secure.storeHosted(PENDING_RECOVERY_KEY, server, notesRoot, pending.toByteArray(Charsets.UTF_8))
        // The key is shown from this record and nowhere else: a write that did
        // not stick would lose it, so prove it reads back before the engine
        // sends anything to the server.
        if (secure.loadHosted(PENDING_RECOVERY_KEY, server, notesRoot) == null) {
            throw SecretWriteException("the Keystore did not keep the recovery key")
        }
    }

    override fun deletePendingRecoveryKey() =
        write { secure.clearHosted(PENDING_RECOVERY_KEY, server, notesRoot) }

    override fun deleteSyncPassword() = refusal { secure.clearPassword() }

    private fun readString(slot: SecureStore.HostedSecret): String? =
        read { secure.loadHosted(slot, server, notesRoot)?.toString(Charsets.UTF_8) }

    private fun writeString(slot: SecureStore.HostedSecret, value: String) =
        write { secure.storeHosted(slot, server, notesRoot, value.toByteArray(Charsets.UTF_8)) }

    /**
     * In a debug build, before the first read or write for this server and
     * notes root in this process, take over what a dev build kept before
     * secrets were scoped per server ([SecureStore.adoptLegacyHosted]). Once
     * per process under one lock, because several stores for the same vault
     * exist at once; a refusal leaves it to the next call.
     *
     * Never in a release build: internal prerelease builds (release type,
     * `com.futo.notes`) also wrote per-vault secrets, against the earlier
     * hosted design's staging server, and adopting those onto whatever server
     * this build signs in to would hand one server's tokens and vault key to
     * another. A release build leaves them where they are, unread.
     */
    private fun adoptLegacyOnce() {
        if (!BuildConfig.DEBUG) return
        val scope = "$server|$notesRoot"
        synchronized(ADOPTED) {
            if (scope in ADOPTED) return
            secure.adoptLegacyHosted(server, notesRoot)
            ADOPTED.add(scope)
        }
    }

    private inline fun write(work: () -> Unit) = refusal {
        adoptLegacyOnce()
        work()
    }

    /** One variant for every way the store can say no: there is one thing to do about any of them. */
    private inline fun refusal(work: () -> Unit) {
        try {
            work()
        } catch (e: SecretWriteException) {
            throw SecretStoreException.Refused(e.message ?: "the Keystore refused")
        }
    }

    private inline fun <T> read(work: () -> T): T = try {
        adoptLegacyOnce()
        work()
    } catch (e: SecretWriteException) {
        throw SecretStoreException.Refused(e.message ?: "the Keystore refused")
    }

    private companion object {
        /** Every `server|root` adopted in this process; also the lock. */
        val ADOPTED = mutableSetOf<String>()
        val VAULT_KEY = SecureStore.HostedSecret.VAULT_KEY
        val SESSION = SecureStore.HostedSecret.SESSION_TOKEN
        val REFRESH = SecureStore.HostedSecret.STORAGE_REFRESH_TOKEN
        val ACCOUNT = SecureStore.HostedSecret.VAULT_ACCOUNT
        val PENDING = SecureStore.HostedSecret.PENDING_SIGN_IN
        val FRESH = SecureStore.HostedSecret.FRESH_SIGN_IN
        val PENDING_RECOVERY_KEY = SecureStore.HostedSecret.PENDING_RECOVERY_KEY
    }
}

/**
 * A setup over this vault's Keystore entries for the server this build signs
 * in to. Rust names the server ([hostedServerUrl]: the baked address, or a
 * debug build's override) and both the setup and the entries are built from
 * that one string, so a secret is only ever read back by the server that
 * issued it. Mirrors iOS `HostedSetupClient.forVault`.
 */
fun hostedSetupForVault(secure: SecureStore, notesRoot: String): HostedSetupClient {
    val server = hostedServerUrl()
    return HostedSetupClient.at(server, KeystoreVaultSecretStore(secure, notesRoot, server))
}
