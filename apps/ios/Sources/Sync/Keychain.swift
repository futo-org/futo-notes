import Foundation
import Security

/// Keychain-backed store for this device's sync secrets: the sync password, the
/// 32-byte vault key, and the session token.
///
/// The Rust `SyncClient` session (auth token + vault key) lives in memory only,
/// so a force-quit / cold relaunch loses it. Persisting the password lets the app
/// auto-reconnect on launch (`SyncManager.restoreSession`) and resume live sync
/// without the user re-entering it.
///
/// Tradeoff: an on-device password weakens E2EE (device compromise → password →
/// vault key). Stored as a generic-password item with
/// `kSecAttrAccessibleWhenUnlocked` (readable only while the device is unlocked).
/// Cleared on explicit `disconnect()`, and by a hosted connect — the password
/// is app-global rather than per-vault, so leaving it in place on a device that
/// has moved to hosted sync sent `restoreSession` back to the abandoned
/// self-hosted server at every launch. Rust decides *when*, through
/// `KeychainVaultSecretStore.deleteSyncPassword`; this only says where it
/// lives. → docs/spec/sync.md
///
/// The hosted secrets (`HostedSlot`) are what hosted sync keeps instead of a
/// password (ADR 0003, decision 4), read and written through
/// `KeychainVaultSecretStore`. Their accessors throw where the password's do
/// not: a hosted device that cannot keep its secrets must say so and ask again,
/// rather than appear set up and fail at the first sync.
enum Keychain {
    /// A keychain operation the caller has to know about. Carries the raw
    /// `OSStatus` because that is the only part that says *why* — -34018, for
    /// instance, is a missing entitlement on an unsigned build, not a locked
    /// device.
    struct Failure: Error, CustomStringConvertible {
        let operation: String
        let status: OSStatus

        var description: String { "keychain \(operation) failed: \(status)" }
    }
    // Config-separated service string so dev and prod sync credentials never
    // collide (F10). Debug builds (FUTO_DEBUG_BUILD, set only by the Debug config
    // in project.yml) use the .dev service; Release uses the prod string
    // unchanged. Mirrors the dev/prod bundle-id + data-root + entitlement split.
    #if FUTO_DEBUG_BUILD
        private static let defaultService = "com.futo.notes.dev.sync"
    #else
        private static let defaultService = "com.futo.notes.sync"
    #endif
    private static var service: String {
        AppLaunchConfiguration.keychainService(defaultService: defaultService)
    }

    /// Which secret an item holds, and the keychain account it lives under.
    ///
    /// The password keeps the bare account name it has always had, so items
    /// written by earlier versions keep resolving. A hosted secret is scoped
    /// to the server that issued it as well as to the notes root, as
    /// `<slot>|<server>|<root>` — the desktop keyring's own account shape — so
    /// a setup pointed at any other server finds nothing to send there, and a
    /// device can hold a key for one vault while a `FUTO_NOTES_DATA_DIR`
    /// override points the app at another.
    enum Secret {
        case syncPassword
        case hosted(HostedSlot, server: String, notesRoot: String)
        /// Where a pre-launch dev build kept a hosted secret, scoped by notes
        /// root only. Read once, by `adoptLegacyHostedItems`, and removed.
        case legacyHosted(HostedSlot, notesRoot: String)

        var account: String {
            switch self {
            case .syncPassword: return "syncPassword"
            case .hosted(let slot, let server, let notesRoot):
                return "\(slot.prefix)|\(server)|\(notesRoot)"
            case .legacyHosted(let slot, let notesRoot):
                return "\(slot.legacyPrefix):\(notesRoot)"
            }
        }

        fileprivate var isHosted: Bool {
            if case .syncPassword = self { return false }
            return true
        }
    }

    /// The hosted secrets: the vault key, the session token, the rotating
    /// storage refresh token, the account the vault key belongs to, the
    /// sign-in in progress (its PKCE verifier and `state`) and a recovery key
    /// the person has not yet confirmed saving. Beside them, not a secret:
    /// whether the next sign-in must ask for credentials, which signing out
    /// sets and a completed sign-in clears.
    enum HostedSlot: CaseIterable {
        case vaultKey
        case session
        case storageRefreshToken
        case vaultAccount
        case pendingSignIn
        case freshSignIn
        case pendingRecoveryKey

        /// Matches the desktop keyring's slot names (`password_store/mod.rs`).
        var prefix: String {
            switch self {
            case .vaultKey: return "vault-key"
            case .session: return "hosted-session"
            case .storageRefreshToken: return "storage-refresh"
            case .vaultAccount: return "vault-account"
            case .pendingSignIn: return "sign-in-pending"
            case .freshSignIn: return "sign-in-fresh"
            case .pendingRecoveryKey: return "recovery-key-pending"
            }
        }

        fileprivate var legacyPrefix: String {
            switch self {
            case .vaultKey: return "vaultKey"
            case .session: return "sessionToken"
            case .storageRefreshToken: return "storageRefreshToken"
            case .vaultAccount: return "vaultAccount"
            case .pendingSignIn: return "pendingSignIn"
            case .freshSignIn: return "freshSignIn"
            case .pendingRecoveryKey: return "pendingRecoveryKey"
            }
        }
    }

    /// Bytes in a vault key — the symmetric key the sync engine encrypts notes
    /// with. A stored item of any other length is refused rather than returned.
    static let vaultKeyByteCount = 32

    /// The persisted sync password, or `nil` if none is stored. Setting `nil`
    /// removes the item.
    static var syncPassword: String? {
        get { readString(.syncPassword) }
        set {
            if let value = newValue {
                try? write(Data(value.utf8), .syncPassword)
            } else {
                try? delete(.syncPassword)
            }
        }
    }

    /// Forget the stored sync password, reporting a Keychain refusal instead
    /// of swallowing it. The property above stays non-throwing for the call
    /// sites that have nothing to do about a failure; the hosted connect does,
    /// because a password that outlives it is the bug this exists to prevent.
    static func deleteSyncPassword() throws {
        try delete(.syncPassword)
    }

    // ── Hosted secrets ───────────────────────────────────────────────────

    /// Every hosted secret is written in place (`SecItemUpdate`, adding only
    /// when there is nothing to update), never deleted and re-added: the
    /// refresh token rotates on every exchange and the server has already
    /// spent the old one, so a crash between a delete and an add would lose
    /// the only token that still works.
    ///
    /// **Backup-restorable, never synced** (ADR 0014, decision 17). All of
    /// them are `kSecAttrAccessibleAfterFirstUnlock` — readable once the
    /// phone has been unlocked since it booted, so a sync woken in the
    /// background can still exchange a token — and never
    /// `kSecAttrSynchronizable`, so they reach an encrypted backup but never
    /// iCloud Keychain. A phone restored from a backup therefore comes back
    /// with a consistent set: the key, the account it belongs to, the session
    /// and the refresh token together. The cost: restoring that backup onto a
    /// *second* phone while the first is still in use puts one refresh-token
    /// chain on two devices, and the server's reuse detection signs both out.
    ///
    /// A read that fails for any reason other than "nothing stored" throws
    /// rather than answering `nil`: Rust treats `nil` as "this device was
    /// never set up", and a locked or refusing Keychain is not that.
    static func kept(_ secret: Secret) throws -> Data? {
        var query = baseQuery(secret)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = item as? Data else {
            throw Failure(operation: "read", status: status)
        }
        return data
    }

    static func keptString(_ secret: Secret) throws -> String? {
        guard let data = try kept(secret) else { return nil }
        guard let value = String(data: data, encoding: .utf8) else {
            throw Failure(operation: "read", status: errSecDecode)
        }
        return value
    }

    /// Writes in place, with `hostedAccessibility` on every update.
    static func keep(_ data: Data, _ secret: Secret) throws {
        let update: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: hostedAccessibility,
        ]
        let status = SecItemUpdate(baseQuery(secret) as CFDictionary, update as CFDictionary)
        if status == errSecSuccess { return }
        guard status == errSecItemNotFound else {
            throw Failure(operation: "update", status: status)
        }
        var add = baseQuery(secret)
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = hostedAccessibility
        let added = SecItemAdd(add as CFDictionary, nil)
        if added == errSecDuplicateItem {
            // Another writer added it between our update and add: update it.
            let retried = SecItemUpdate(baseQuery(secret) as CFDictionary, update as CFDictionary)
            guard retried == errSecSuccess else {
                throw Failure(operation: "update", status: retried)
            }
            return
        }
        guard added == errSecSuccess else { throw Failure(operation: "add", status: added) }
    }

    static func keep(_ value: String, _ secret: Secret) throws {
        try keep(Data(value.utf8), secret)
    }

    static func forget(_ secret: Secret) throws {
        try delete(secret)
    }

    /// Moves what a dev build kept before secrets were scoped per server —
    /// scoped by notes root only, and the rotating ones `…ThisDeviceOnly` —
    /// onto this server's accounts with `hostedAccessibility`, then removes
    /// the old items. Debug builds only (see `KeychainVaultSecretStore`).
    ///
    /// All or nothing, so the result is a set one sign-in produced: if this
    /// server already has any hosted item for this root, the old items are
    /// only removed, never merged in slot by slot. Each copy is an add, never
    /// an update, so it cannot overwrite a token rotated meanwhile. Copy before
    /// delete: a crash between the two leaves both, and the next run, finding
    /// current items, removes the old ones.
    static func adoptLegacyHostedItems(server: String, notesRoot: String) throws {
        var legacy: [(HostedSlot, Data)] = []
        for slot in HostedSlot.allCases {
            if let data = try kept(.legacyHosted(slot, notesRoot: notesRoot)) {
                legacy.append((slot, data))
            }
        }
        guard !legacy.isEmpty else { return }
        let hasCurrent = try HostedSlot.allCases.contains { slot in
            try kept(.hosted(slot, server: server, notesRoot: notesRoot)) != nil
        }
        if !hasCurrent {
            for (slot, data) in legacy {
                var add = baseQuery(.hosted(slot, server: server, notesRoot: notesRoot))
                add[kSecValueData as String] = data
                add[kSecAttrAccessible as String] = hostedAccessibility
                let status = SecItemAdd(add as CFDictionary, nil)
                guard status == errSecSuccess || status == errSecDuplicateItem else {
                    throw Failure(operation: "adopt", status: status)
                }
            }
        }
        for (slot, _) in legacy {
            try delete(.legacyHosted(slot, notesRoot: notesRoot))
        }
    }

    /// See `kept`: restorable from an encrypted backup, never synced, and
    /// readable in the background once the phone has been unlocked.
    static let hostedAccessibility = kSecAttrAccessibleAfterFirstUnlock

    // ── Keychain plumbing ────────────────────────────────────────────────

    private static func baseQuery(_ secret: Secret) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: secret.account,
        ]
        // Said outright rather than left to the default: a hosted secret is
        // never an iCloud Keychain item.
        if secret.isHosted { query[kSecAttrSynchronizable as String] = kCFBooleanFalse }
        return query
    }

    private static func read(_ secret: Secret) -> Data? {
        var query = baseQuery(secret)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        guard status == errSecSuccess else {
            // errSecItemNotFound (-25300) is normal (nothing stored yet). Anything
            // else — e.g. -34018 (missing entitlement on an unsigned build) — is a
            // real failure worth surfacing rather than silently swallowing.
            if status != errSecItemNotFound { NSLog("[Keychain] read failed: \(status)") }
            return nil
        }
        return item as? Data
    }

    private static func readString(_ secret: Secret) -> String? {
        guard let data = read(secret) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    @discardableResult
    private static func write(_ value: Data, _ secret: Secret) throws -> OSStatus {
        // Replace any existing item so the latest secret always wins.
        SecItemDelete(baseQuery(secret) as CFDictionary)
        var query = baseQuery(secret)
        query[kSecValueData as String] = value
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlocked
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else {
            NSLog("[Keychain] write failed: \(status)")
            throw Failure(operation: "write", status: status)
        }
        return status
    }

    /// Deleting something that is not there succeeds: a device that was never
    /// set up must be able to sign out without an error.
    private static func delete(_ secret: Secret) throws {
        let status = SecItemDelete(baseQuery(secret) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            NSLog("[Keychain] delete failed: \(status)")
            throw Failure(operation: "delete", status: status)
        }
    }
}
