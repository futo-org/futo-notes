package com.futo.notes

import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.security.keystore.KeyPermanentlyInvalidatedException
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Android Keystore-backed storage for this device's sync secrets [sync.md:91]:
 * the sync password, the 32-byte vault key, and the session token. The
 * AES-256/GCM key never leaves the Keystore (alias "futo.sync", non-
 * exportable); prefs hold only the base64 iv + ciphertext, so neither a prefs
 * dump nor a device backup exposes a secret. Keystore + prefs I/O — call
 * every method off the main thread.
 *
 * The password keeps the unscoped pref keys it has always had, so an existing
 * install's saved password keeps loading. The hosted secrets are scoped by the
 * hosted server that issued them and the notes root ([hostedKey]), because a
 * device can hold a key for one vault while the storage mode points the app at
 * another, and a secret must only ever go back to the server that minted it.
 *
 * **Every write is durable or it throws.** Writes `commit()` and raise
 * [SecretWriteException] when the Keystore or the preferences file refuses,
 * never `apply()`: the storage refresh token rotates on every exchange and the
 * server has already spent the old one, so a write that only *probably*
 * reached disk could strand the device with a token nobody accepts.
 *
 * The vault key and session token are read and written by
 * KeystoreVaultSecretStore. They exist because the hosted flow holds a vault key
 * instead of a password (client ADR 0003), and the other two shells — the
 * desktop keyring and the iOS Keychain — grew the same three operations in the
 * same change.
 */
class SecureStore(private val prefs: SharedPreferences) {

    fun storePassword(password: String) {
        storeSecret(
            "storePassword",
            Prefs.SYNC_PASSWORD_IV,
            Prefs.SYNC_PASSWORD_CT,
            password.toByteArray(Charsets.UTF_8),
        )
    }

    /** Whether a self-hosted password is stored, read off the preference keys:
     *  no Keystore work, so a transient Keystore failure never reads as none. */
    fun hasPassword(): Boolean = prefs.contains(Prefs.SYNC_PASSWORD_CT)

    fun loadPassword(): String? {
        val plaintext =
            loadSecret("loadPassword", Prefs.SYNC_PASSWORD_IV, Prefs.SYNC_PASSWORD_CT) ?: return null
        return String(plaintext, Charsets.UTF_8)
    }

    internal fun loadPasswordStrictly(): String? =
        loadSecretStrictly("loadPasswordStrictly", Prefs.SYNC_PASSWORD_IV, Prefs.SYNC_PASSWORD_CT)
            ?.toString(Charsets.UTF_8)

    fun clearPassword() {
        clearSecret(Prefs.SYNC_PASSWORD_IV, Prefs.SYNC_PASSWORD_CT)
    }

    // ── Hosted secrets ───────────────────────────────────────────────────

    /**
     * One hosted secret, scoped to the hosted server that issued it and the
     * notes root, under [hostedKey]. Every read is strict: only "nothing
     * stored" and a Keystore key gone for good answer null, because the engine
     * reads null as "this device was never set up".
     */
    fun storeHosted(slot: HostedSecret, server: String, notesRoot: String, value: ByteArray) {
        if (slot == HostedSecret.VAULT_KEY && value.size != VAULT_KEY_BYTES) {
            throw SecretWriteException("refusing to store a ${value.size}-byte vault key")
        }
        storeSecret(
            "store${slot.name}",
            hostedKey(slot.ivKey, server, notesRoot),
            hostedKey(slot.ctKey, server, notesRoot),
            value,
        )
    }

    fun loadHosted(slot: HostedSecret, server: String, notesRoot: String): ByteArray? {
        val value = loadSecretStrictly(
            "load${slot.name}",
            hostedKey(slot.ivKey, server, notesRoot),
            hostedKey(slot.ctKey, server, notesRoot),
        ) ?: return null
        if (slot == HostedSecret.VAULT_KEY && value.size != VAULT_KEY_BYTES) {
            android.util.Log.e(
                "SecureStore",
                "stored vault key is ${value.size} bytes, expected $VAULT_KEY_BYTES",
            )
            return null
        }
        return value
    }

    fun clearHosted(slot: HostedSecret, server: String, notesRoot: String) {
        clearSecret(hostedKey(slot.ivKey, server, notesRoot), hostedKey(slot.ctKey, server, notesRoot))
    }

    /**
     * Forgets every hosted secret kept for [notesRoot] under any server (and the
     * unscoped keys a dev build kept before secrets were scoped per server), in one
     * `commit()`, for a folder about to receive a copy of the vault. Other
     * folders' secrets, and the app-wide password, are untouched.
     */
    fun clearAllHostedFor(notesRoot: String) {
        val edit = prefs.edit()
        hostedKeysFor(prefs.all.keys, notesRoot).forEach { edit.remove(it) }
        if (!edit.commit()) {
            throw SecretWriteException("clearing a folder's secrets: the preferences file was not written")
        }
    }

    /**
     * Moves what a dev build kept for [notesRoot] before secrets were scoped
     * per server — [scopedKey], notes root only — onto [server]'s keys. The
     * ciphertext moves as it is: the same Keystore key seals both. Debug
     * builds only (see [com.futo.notes.sync.hosted.KeystoreVaultSecretStore]).
     *
     * All or nothing, in one `commit()`: if [server] already has any hosted
     * secret for this root, the old pairs are only removed, never merged in
     * slot by slot, so the result is always a set one sign-in produced; and a
     * crash leaves either the old pairs or the new ones, never a mixture.
     */
    fun adoptLegacyHosted(server: String, notesRoot: String) {
        val legacy = HostedSecret.entries.filter {
            prefs.contains(scopedKey(it.ivKey, notesRoot)) || prefs.contains(scopedKey(it.ctKey, notesRoot))
        }
        if (legacy.isEmpty()) return
        val hasCurrent = HostedSecret.entries.any { prefs.contains(hostedKey(it.ctKey, server, notesRoot)) }
        val edit = prefs.edit()
        for (slot in legacy) {
            val oldIv = scopedKey(slot.ivKey, notesRoot)
            val oldCt = scopedKey(slot.ctKey, notesRoot)
            val iv = prefs.getString(oldIv, null)
            val ct = prefs.getString(oldCt, null)
            if (!hasCurrent && iv != null && ct != null) {
                edit.putString(hostedKey(slot.ivKey, server, notesRoot), iv)
                    .putString(hostedKey(slot.ctKey, server, notesRoot), ct)
            }
            edit.remove(oldIv).remove(oldCt)
        }
        if (!edit.commit()) {
            throw SecretWriteException("adopting earlier secrets: the preferences file was not written")
        }
    }

    /** The hosted secrets, each a pair of pref keys scoped by [hostedKey]. */
    enum class HostedSecret(val ivKey: String, val ctKey: String) {
        VAULT_KEY(Prefs.VAULT_KEY_IV, Prefs.VAULT_KEY_CT),
        SESSION_TOKEN(Prefs.SESSION_TOKEN_IV, Prefs.SESSION_TOKEN_CT),
        STORAGE_REFRESH_TOKEN(Prefs.STORAGE_REFRESH_TOKEN_IV, Prefs.STORAGE_REFRESH_TOKEN_CT),
        PENDING_SIGN_IN(Prefs.PENDING_SIGN_IN_IV, Prefs.PENDING_SIGN_IN_CT),
        VAULT_ACCOUNT(Prefs.VAULT_ACCOUNT_IV, Prefs.VAULT_ACCOUNT_CT),
        FRESH_SIGN_IN(Prefs.FRESH_SIGN_IN_IV, Prefs.FRESH_SIGN_IN_CT),
        PENDING_RECOVERY_KEY(Prefs.PENDING_RECOVERY_KEY_IV, Prefs.PENDING_RECOVERY_KEY_CT),
    }

    // ── Keystore envelope ────────────────────────────────────────────────

    /**
     * Encrypts and writes both halves in one `commit()`, which returns only
     * once the preferences file is on disk. The iv and ciphertext replace the
     * old pair together, so a crash leaves either the old secret or the new
     * one, never half of each.
     */
    private fun storeSecret(what: String, ivKey: String, ctKey: String, plaintext: ByteArray) {
        val written = try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
            val ciphertext = cipher.doFinal(plaintext)
            prefs.edit()
                .putString(ivKey, Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .putString(ctKey, Base64.encodeToString(ciphertext, Base64.NO_WRAP))
                .commit()
        } catch (e: Exception) {
            android.util.Log.e("SecureStore", "$what failed", e)
            throw SecretWriteException("$what failed: ${e.message}", e)
        }
        if (!written) throw SecretWriteException("$what: the preferences file was not written")
    }

    private fun loadSecret(what: String, ivKey: String, ctKey: String): ByteArray? {
        val iv = prefs.getString(ivKey, null) ?: return null
        val ct = prefs.getString(ctKey, null) ?: return null
        return try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateKey(),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            cipher.doFinal(Base64.decode(ct, Base64.NO_WRAP))
        } catch (e: Exception) {
            // Key invalidated (OS reinstall, keystore wipe) — treat as no session.
            android.util.Log.e("SecureStore", "$what failed", e)
            null
        }
    }

    /**
     * Like [loadSecret], but only "nothing stored" and a Keystore key that is
     * gone for good (an OS reinstall, a wiped keystore — the stored value can
     * never be read again) answer null. Anything else throws: the engine reads
     * null as "this device was never set up", and a Keystore that merely
     * failed this once is not that.
     */
    private fun loadSecretStrictly(what: String, ivKey: String, ctKey: String): ByteArray? {
        val iv = prefs.getString(ivKey, null) ?: return null
        val ct = prefs.getString(ctKey, null) ?: return null
        return try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateKey(),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            cipher.doFinal(Base64.decode(ct, Base64.NO_WRAP))
        } catch (e: KeyPermanentlyInvalidatedException) {
            android.util.Log.e("SecureStore", "$what: key invalidated", e)
            null
        } catch (e: UnrecoverableKeyException) {
            android.util.Log.e("SecureStore", "$what: key unrecoverable", e)
            null
        } catch (e: AEADBadTagException) {
            // Sealed under a key that no longer exists: unreadable for good.
            android.util.Log.e("SecureStore", "$what: sealed under another key", e)
            null
        } catch (e: Exception) {
            android.util.Log.e("SecureStore", "$what failed", e)
            throw SecretWriteException("$what failed: ${e.message}", e)
        }
    }

    private fun clearSecret(ivKey: String, ctKey: String) {
        val written = prefs.edit()
            .remove(ivKey)
            .remove(ctKey)
            .commit()
        if (!written) throw SecretWriteException("clearing a secret: the preferences file was not written")
    }

    private fun getOrCreateKey(): SecretKey {
        val keystore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keystore.getEntry(KEY_ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    companion object {
        /**
         * Bytes in a vault key — the symmetric key the sync engine encrypts
         * notes with.
         */
        const val VAULT_KEY_BYTES = 32

        /**
         * The pref key a per-vault secret lives under. A SharedPreferences key is
         * the only handle on a stored value, so these strings are storage
         * compatibility, not cosmetics.
         */
        fun scopedKey(base: String, notesRoot: String): String = "$base:$notesRoot"

        /**
         * The pref key a hosted secret lives under: `<slot>|<server>|<root>`,
         * the desktop keyring's and the iOS Keychain's own shape. Scoped to
         * the server that issued it, so a setup pointed at any other server
         * finds nothing to send there.
         */
        fun hostedKey(base: String, server: String, notesRoot: String): String =
            "$base|$server|$notesRoot"

        /** Which of [allKeys] hold a hosted secret of [notesRoot]: [hostedKey] under any
         *  server, or [scopedKey]. Parsed, not suffix-matched, so `/a/b` never claims `/x/a/b`. */
        fun hostedKeysFor(allKeys: Collection<String>, notesRoot: String): List<String> {
            val bases = HostedSecret.entries.flatMap { listOf(it.ivKey, it.ctKey) }.toSet()
            return allKeys.filter { key ->
                val parts = key.split('|', limit = 3)
                (parts.size == 3 && parts[0] in bases && parts[2] == notesRoot) ||
                    bases.any { key == scopedKey(it, notesRoot) }
            }
        }

        private const val KEYSTORE = "AndroidKeyStore"
        private const val KEY_ALIAS = "futo.sync"
        private const val TRANSFORM = "AES/GCM/NoPadding"
    }
}

/**
 * The Keystore or the preferences file refused: a secret this device did not
 * keep, forget, or could not read this time.
 */
class SecretWriteException(message: String, cause: Throwable? = null) : Exception(message, cause)
