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
    private func uniqueRoot() -> String {
        "/tmp/hosted-tests/\(UUID().uuidString)"
    }

    @Test("an unset device answers nil rather than failing")
    func nothingStoredIsNotAnError() throws {
        let store = KeychainVaultSecretStore(notesRoot: uniqueRoot())
        #expect(try store.vaultKey() == nil)
        #expect(try store.sessionToken() == nil)
    }

    @Test("the vault key and the session token round-trip")
    func roundTrip() throws {
        let root = uniqueRoot()
        let store = KeychainVaultSecretStore(notesRoot: root)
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
        let store = KeychainVaultSecretStore(notesRoot: root)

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
        let dev = KeychainVaultSecretStore(notesRoot: uniqueRoot())
        let other = KeychainVaultSecretStore(notesRoot: uniqueRoot())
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
        let store = KeychainVaultSecretStore(notesRoot: root)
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
        let store = KeychainVaultSecretStore(notesRoot: uniqueRoot())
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

    @Test("the rotating refresh token never leaves this device in a backup")
    func refreshTokenIsThisDeviceOnly() throws {
        let root = uniqueRoot()
        let store = KeychainVaultSecretStore(notesRoot: root)
        defer { try? store.deleteStorageRefreshToken() }
        try store.setStorageRefreshToken(token: "refresh")

        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrAccount as String: Keychain.Secret.storageRefreshToken(notesRoot: root).account,
            kSecReturnAttributes as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: AnyObject?
        #expect(SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess)
        let attributes = try #require(item as? [String: Any])
        #expect(
            attributes[kSecAttrAccessible as String] as? String
                == kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)
    }

    @Test("a key that is not 32 bytes is refused rather than stored short")
    func wrongLengthIsRefused() {
        let store = KeychainVaultSecretStore(notesRoot: uniqueRoot())
        #expect(throws: (any Error).self) {
            try store.setVaultKey(key: Data(repeating: 1, count: 16))
        }
    }
}
