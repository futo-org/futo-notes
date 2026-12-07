import Foundation
import Security
import Testing

@testable import FutoNotesNative

/// What a hosted device keeps, against the real Keychain.
///
/// This is what makes "never asks for a password again" true: Rust reads these
/// two entries on a cold start and answers `ready` without anything being
/// typed. Each test uses a unique notes root so it cannot collide with — or
/// clobber — the simulator's real entries.
@Suite("Keychain vault secret store")
struct KeychainVaultSecretStoreTests {
    private static let server = "http://127.0.0.1:9"

    private func uniqueRoot() -> String {
        "/tmp/hosted-tests/\(UUID().uuidString)"
    }

    private func makeStore(_ root: String, server: String = KeychainVaultSecretStoreTests.server)
        -> KeychainVaultSecretStore
    {
        KeychainVaultSecretStore(notesRoot: root, server: server)
    }

    /// The raw attributes of one item, as the Keychain holds it.
    private func attributes(_ secret: Keychain.Secret) throws -> [String: Any] {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrAccount as String: secret.account,
            kSecReturnAttributes as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: AnyObject?
        #expect(SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess)
        return try #require(item as? [String: Any])
    }

    @Test("an unset device answers nil rather than failing")
    func nothingStoredIsNotAnError() throws {
        let store = makeStore(uniqueRoot())
        #expect(try store.vaultKey() == nil)
        #expect(try store.sessionToken() == nil)
    }

    @Test("the vault key and the session token round-trip")
    func roundTrip() throws {
        let root = uniqueRoot()
        let store = makeStore(root)
        defer {
            try? store.deleteVaultKey()
            try? store.deleteSessionToken()
        }

        let key = Data((0..<32).map { UInt8($0) })
        try store.setVaultKey(key: key)
        try store.setSessionToken(token: "session-token")

        #expect(try store.vaultKey() == key)
        #expect(try store.sessionToken() == "session-token")

        // A second write replaces rather than duplicating, so a re-unlock does
        // not leave two items one of which is stale.
        let replacement = Data((0..<32).map { UInt8(255 - $0) })
        try store.setVaultKey(key: replacement)
        #expect(try store.vaultKey() == replacement)
    }

    @Test("signing out leaves nothing behind, and doing it twice still succeeds")
    func deleteIsIdempotent() throws {
        let root = uniqueRoot()
        let store = makeStore(root)

        try store.setVaultKey(key: Data(repeating: 7, count: 32))
        try store.setSessionToken(token: "session-token")

        try store.deleteVaultKey()
        try store.deleteSessionToken()
        #expect(try store.vaultKey() == nil)
        #expect(try store.sessionToken() == nil)

        try store.deleteVaultKey()
        try store.deleteSessionToken()
    }

    @Test("two vaults on one device never see each other's key")
    func scopedPerNotesRoot() throws {
        let dev = makeStore(uniqueRoot())
        let other = makeStore(uniqueRoot())
        defer { try? dev.deleteVaultKey() }

        try dev.setVaultKey(key: Data(repeating: 1, count: 32))

        #expect(try other.vaultKey() == nil)
    }

    @Test("a hosted connect clears the self-hosted password and keeps its own secrets")
    func clearsTheSelfHostedPassword() throws {
        // The app-global entry is shared with whatever this simulator already
        // had, so put it back afterwards rather than QA-wiping it.
        let existing = Keychain.syncPassword
        defer { Keychain.syncPassword = existing }

        let root = uniqueRoot()
        let store = makeStore(root)
        defer {
            try? store.deleteVaultKey()
            try? store.deleteSessionToken()
        }

        Keychain.syncPassword = "the password for my own server"
        try store.setVaultKey(key: Data(repeating: 3, count: 32))
        try store.setSessionToken(token: "session-token")

        try store.deleteSyncPassword()

        #expect(Keychain.syncPassword == nil)
        // The two hosted secrets have to survive it, or the connect that just
        // cleared the password would have nothing left to resume with.
        #expect(try store.vaultKey() == Data(repeating: 3, count: 32))
        #expect(try store.sessionToken() == "session-token")

        // Every launch's repeat connect clears it again; a device that never
        // had one must not fail.
        try store.deleteSyncPassword()
    }

    @Test("the refresh token, the sign-in in progress and the vault's account are kept in place")
    func keptInPlace() throws {
        let store = makeStore(uniqueRoot())
        defer {
            try? store.deleteStorageRefreshToken()
            try? store.deletePendingSignIn()
            try? store.deleteVaultAccount()
        }
        #expect(try store.storageRefreshToken() == nil)
        #expect(try store.pendingSignIn() == nil)
        #expect(try store.vaultAccount() == nil)

        try store.setStorageRefreshToken(token: "refresh-1")
        try store.setPendingSignIn(pending: #"{"state":"s"}"#)
        try store.setVaultAccount(userId: "user-1")
        // A rotation overwrites the one item rather than adding a second.
        try store.setStorageRefreshToken(token: "refresh-2")

        #expect(try store.storageRefreshToken() == "refresh-2")
        #expect(try store.pendingSignIn() == #"{"state":"s"}"#)
        #expect(try store.vaultAccount() == "user-1")

        try store.deleteStorageRefreshToken()
        try store.deletePendingSignIn()
        try store.deleteVaultAccount()
        #expect(try store.storageRefreshToken() == nil)
        // Deleting what is gone still succeeds.
        try store.deleteStorageRefreshToken()
    }

    @Test("an unsaved recovery key is kept as Rust wrote it until Rust deletes it")
    func pendingRecoveryKey() throws {
        let store = makeStore(uniqueRoot())
        defer { try? store.deletePendingRecoveryKey() }
        #expect(try store.pendingRecoveryKey() == nil)

        // Opaque to this shell: what Rust wrote is what it reads back.
        let pending = #"{"key":"ABCD-EFGH","replaces_old":false}"#
        try store.setPendingRecoveryKey(pending: pending)
        #expect(try store.pendingRecoveryKey() == pending)
        let replacement = #"{"key":"JKMN-PQRS","replaces_old":true}"#
        try store.setPendingRecoveryKey(pending: replacement)
        #expect(try store.pendingRecoveryKey() == replacement)

        try store.deletePendingRecoveryKey()
        #expect(try store.pendingRecoveryKey() == nil)
        try store.deletePendingRecoveryKey()
    }

    @Test("the fresh-sign-in flag is kept until cleared, and clearing it twice succeeds")
    func freshSignInFlag() throws {
        let store = makeStore(uniqueRoot())
        defer { try? store.setFreshSignIn(due: false) }
        #expect(try store.freshSignIn() == false)
        try store.setFreshSignIn(due: true)
        try store.setFreshSignIn(due: true)
        #expect(try store.freshSignIn() == true)
        try store.setFreshSignIn(due: false)
        #expect(try store.freshSignIn() == false)
        try store.setFreshSignIn(due: false)
    }

    @Test("every hosted secret is backup-restorable and never synced")
    func hostedSecretsRestoreFromABackup() throws {
        let root = uniqueRoot()
        let store = makeStore(root)
        defer {
            try? store.deleteVaultKey()
            try? store.deleteSessionToken()
            try? store.deleteStorageRefreshToken()
            try? store.deleteVaultAccount()
            try? store.deletePendingRecoveryKey()
        }
        try store.setVaultKey(key: Data(repeating: 5, count: 32))
        try store.setSessionToken(token: "session")
        try store.setStorageRefreshToken(token: "refresh")
        try store.setVaultAccount(userId: "user-1")
        try store.setPendingRecoveryKey(pending: #"{"key":"K","replaces_old":true}"#)

        // An unsaved recovery key opens the vault as the vault key does, so it
        // gets exactly the vault key's protection.
        for slot in [
            Keychain.HostedSlot.vaultKey, .session, .storageRefreshToken, .vaultAccount,
            .pendingRecoveryKey,
        ] {
            let item = try attributes(.hosted(slot, server: Self.server, notesRoot: root))
            #expect(
                item[kSecAttrAccessible as String] as? String
                    == kSecAttrAccessibleAfterFirstUnlock as String, "\(slot)")
            #expect((item[kSecAttrSynchronizable as String] as? Bool ?? false) == false, "\(slot)")
        }
    }

    @Test("a secret is read back only by the server that issued it")
    func scopedPerServer() throws {
        let root = uniqueRoot()
        let here = makeStore(root)
        let elsewhere = makeStore(root, server: "https://notes.example")
        defer { try? here.deleteStorageRefreshToken() }

        try here.setStorageRefreshToken(token: "refresh")

        #expect(try elsewhere.storageRefreshToken() == nil)
        #expect(try here.storageRefreshToken() == "refresh")
    }

    /// Writes items where a dev build kept them before secrets were scoped
    /// per server: per notes root only, some `…ThisDeviceOnly`.
    private func writeLegacy(_ root: String) -> [(Keychain.HostedSlot, Data)] {
        let legacy: [(Keychain.HostedSlot, Data, CFString)] = [
            (.vaultKey, Data(repeating: 9, count: 32), kSecAttrAccessibleWhenUnlocked),
            (.session, Data("old-session".utf8), kSecAttrAccessibleWhenUnlocked),
            (
                .storageRefreshToken, Data("old-refresh".utf8),
                kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            ),
            (.vaultAccount, Data("user-1".utf8), kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly),
        ]
        for (slot, data, accessibility) in legacy {
            let add: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: AppLaunchConfiguration.keychainService(
                    defaultService: "com.futo.notes.dev.sync"),
                kSecAttrAccount as String: Keychain.Secret.legacyHosted(slot, notesRoot: root)
                    .account,
                kSecValueData as String: data,
                kSecAttrAccessible as String: accessibility,
            ]
            #expect(SecItemAdd(add as CFDictionary, nil) == errSecSuccess)
        }
        return legacy.map { ($0.0, $0.1) }
    }

    private func forgetAll(_ store: KeychainVaultSecretStore) {
        try? store.deleteVaultKey()
        try? store.deleteSessionToken()
        try? store.deleteStorageRefreshToken()
        try? store.deleteVaultAccount()
    }

    @Test("what a dev build kept per vault only is adopted, made restorable, and removed")
    func adoptsLegacyItems() throws {
        let root = uniqueRoot()
        let legacy = writeLegacy(root)
        let current = makeStore(root)
        defer { forgetAll(current) }

        #expect(try current.vaultKey() == Data(repeating: 9, count: 32))
        #expect(try current.sessionToken() == "old-session")
        #expect(try current.storageRefreshToken() == "old-refresh")
        #expect(try current.vaultAccount() == "user-1")
        for (slot, _) in legacy {
            #expect(try Keychain.kept(.legacyHosted(slot, notesRoot: root)) == nil, "\(slot)")
            let item = try attributes(.hosted(slot, server: Self.server, notesRoot: root))
            #expect(
                item[kSecAttrAccessible as String] as? String
                    == kSecAttrAccessibleAfterFirstUnlock as String, "\(slot)")
        }
    }

    @Test("a server that already has a set keeps it whole; old items are dropped, not merged")
    func adoptionNeverMergesIntoACurrentSet() throws {
        let root = uniqueRoot()
        let legacy = writeLegacy(root)
        try Keychain.keep(
            "new-session", .hosted(.session, server: Self.server, notesRoot: root))
        let current = makeStore(root)
        defer { forgetAll(current) }

        #expect(try current.sessionToken() == "new-session")
        #expect(try current.vaultKey() == nil)
        #expect(try current.storageRefreshToken() == nil)
        #expect(try current.vaultAccount() == nil)
        for (slot, _) in legacy {
            #expect(try Keychain.kept(.legacyHosted(slot, notesRoot: root)) == nil, "\(slot)")
        }
    }

    @Test("a key that is not 32 bytes is refused rather than stored short")
    func wrongLengthIsRefused() {
        let store = makeStore(uniqueRoot())
        #expect(throws: (any Error).self) {
            try store.setVaultKey(key: Data(repeating: 1, count: 16))
        }
    }
}
