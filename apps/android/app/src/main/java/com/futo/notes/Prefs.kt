package com.futo.notes

/**
 * The single definition of every SharedPreferences name/key the app uses —
 * screens and managers reference these instead of re-declaring string
 * literals (one definition, no drift).
 */
object Prefs {
    const val FILE = "futo_prefs"

    const val THEME = "theme_mode"

    const val LANGUAGE = "language"

    const val SORT_ORDER = "sort_order"

    // Vault storage location [app.md]. One of StorageMode (DEVICE/APP/INTERNAL).
    // Absent = undecided: a fresh install shows the storage picker; an existing
    // install (non-empty internal vault) is grandfathered on INTERNAL.
    const val STORAGE_MODE = "storage_mode"

    // The Device storage folder the user chose, as an absolute path. Absent =
    // the default `Documents/FUTO Notes`. Read only while STORAGE_MODE is
    // DEVICE; written with it in one commit (StorageChoice).
    const val DEVICE_FOLDER = "device_folder"

    // Sync session persistence [sync.md:91]. The server URL is plain; the
    // password is Keystore-encrypted by SecureStore (iv + ciphertext only).
    const val SYNC_SERVER_URL = "sync_server_url"
    const val SYNC_PASSWORD_IV = "sync_password_iv"
    const val SYNC_PASSWORD_CT = "sync_password_ct"

    // The vault key and session token the hosted sync flow will hold instead of
    // a password (client ADR 0003). Same Keystore envelope as the password, but
    // suffixed with the notes root by SecureStore.scopedKey, so one install can
    // hold secrets for more than one vault.
    const val VAULT_KEY_IV = "vault_key_iv"
    const val VAULT_KEY_CT = "vault_key_ct"
    const val SESSION_TOKEN_IV = "session_token_iv"
    const val SESSION_TOKEN_CT = "session_token_ct"

    // The regional service's rotating storage refresh token, the sign-in in
    // progress (PKCE verifier and state, while the browser is open) and the
    // account the vault key belongs to (client ADR 0014). Scoped the same way.
    const val STORAGE_REFRESH_TOKEN_IV = "storage_refresh_token_iv"
    const val STORAGE_REFRESH_TOKEN_CT = "storage_refresh_token_ct"
    const val PENDING_SIGN_IN_IV = "pending_sign_in_iv"
    const val PENDING_SIGN_IN_CT = "pending_sign_in_ct"
    const val VAULT_ACCOUNT_IV = "vault_account_iv"
    const val VAULT_ACCOUNT_CT = "vault_account_ct"
    // Present while the next sign-in must ask for credentials: signing out
    // sets it, a completed sign-in clears it. Not a secret; kept beside them.
    const val FRESH_SIGN_IN_IV = "fresh_sign_in_iv"
    const val FRESH_SIGN_IN_CT = "fresh_sign_in_ct"
    // A recovery key the person has not yet confirmed saving, as the engine's
    // own opaque record. Present from vault creation (or "New recovery key")
    // until they tick that they saved it. As secret as the vault key.
    const val PENDING_RECOVERY_KEY_IV = "pending_recovery_key_iv"
    const val PENDING_RECOVERY_KEY_CT = "pending_recovery_key_ct"

    // Crash reporting [settings.md:43]. Enabled defaults ON; always-send OFF.
    const val CRASH_ENABLED = "crash_reporting_enabled"
    const val CRASH_ALWAYS_SEND = "crash_always_send"
    // Imported exit identities, bounded by Android's retained process history.
    const val CRASH_EXITS_IMPORTED = "crash_exits_imported"

    // The paid client license [license.md § Storage]: the two plain strings a
    // license IS, app-private and inside the dev/prod-split package (M3), never
    // in the vault and never in the keystore — it is a receipt, not a secret.
    // Full reset wipes them like every other preference.
    const val LICENSE_KEY = "license_key"
    const val LICENSE_ACTIVATION = "license_activation"
    const val LICENSE_BUY_FROM_ICON_PICKER = "license_buy_from_icon_picker"

    const val FEEDBACK_DRAFT = "feedback_draft"
    const val FEEDBACK_EMAIL = "feedback_email"

    const val CRASHLOG_STAGING = "crashlog_staging"
}
