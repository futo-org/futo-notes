import Foundation

/// Where this device keeps its hosted secrets — the vault key, the session
/// token, the rotating storage refresh token, the sign-in in progress and the
/// vault's account: the iOS Keychain, scoped to one notes root.
///
/// The engine names the secrets and decides when to read or write them
/// (ADR 0003, decision 4); this only says where they live. The vault password
/// is never among them — a device set up by password and one set up by a
/// recovery key are indistinguishable afterwards, and neither is asked for
/// anything again.
///
/// A missing entry is `nil`, never an error, because a device that has not
/// been set up is the ordinary case. A refusal to *keep* a secret is an error,
/// because the alternative is a device that looks set up and is not. UniFFI
/// calls these on Tokio workers, so nothing here touches UI.
///
/// `deleteSyncPassword` is the odd one out, and the one entry here that is not
/// scoped to `notesRoot`: the self-hosted sync password is app-global. The
/// engine clears it the moment a hosted session starts, so this device is
/// never holding both credentials and `SyncManager.restoreSession` cannot
/// mistake a stale password for "this is a self-hosted vault". → sync.md
final class KeychainVaultSecretStore: VaultSecretStore {
    private let notesRoot: String

    init(notesRoot: String) {
        self.notesRoot = notesRoot
    }

    func vaultKey() throws -> Data? {
        Keychain.vaultKey(notesRoot: notesRoot)
    }

    func setVaultKey(key: Data) throws {
        try refusal { try Keychain.setVaultKey(key, notesRoot: notesRoot) }
    }

    func deleteVaultKey() throws {
        try refusal { try Keychain.deleteVaultKey(notesRoot: notesRoot) }
    }

    func sessionToken() throws -> String? {
        Keychain.sessionToken(notesRoot: notesRoot)
    }

    func setSessionToken(token: String) throws {
        try refusal { try Keychain.setSessionToken(token, notesRoot: notesRoot) }
    }

    func deleteSessionToken() throws {
        try refusal { try Keychain.deleteSessionToken(notesRoot: notesRoot) }
    }

    // The rotating storage refresh token, the sign-in in progress and the
    // account the vault key belongs to are kept in place (`Keychain.keep`):
    // updated, never deleted and re-added, so a crash mid-write cannot lose a
    // token the server has already rotated past.

    func storageRefreshToken() throws -> String? {
        try refusal { try Keychain.kept(.storageRefreshToken(notesRoot: notesRoot)) }
    }

    func setStorageRefreshToken(token: String) throws {
        try refusal { try Keychain.keep(token, .storageRefreshToken(notesRoot: notesRoot)) }
    }

    func deleteStorageRefreshToken() throws {
        try refusal { try Keychain.forget(.storageRefreshToken(notesRoot: notesRoot)) }
    }

    func vaultAccount() throws -> String? {
        try refusal { try Keychain.kept(.vaultAccount(notesRoot: notesRoot)) }
    }

    func setVaultAccount(userId: String) throws {
        try refusal { try Keychain.keep(userId, .vaultAccount(notesRoot: notesRoot)) }
    }

    func deleteVaultAccount() throws {
        try refusal { try Keychain.forget(.vaultAccount(notesRoot: notesRoot)) }
    }

    func pendingSignIn() throws -> String? {
        try refusal { try Keychain.kept(.pendingSignIn(notesRoot: notesRoot)) }
    }

    func setPendingSignIn(pending: String) throws {
        try refusal { try Keychain.keep(pending, .pendingSignIn(notesRoot: notesRoot)) }
    }

    func deletePendingSignIn() throws {
        try refusal { try Keychain.forget(.pendingSignIn(notesRoot: notesRoot)) }
    }

    func deleteSyncPassword() throws {
        try refusal { try Keychain.deleteSyncPassword() }
    }

    /// The engine has one variant for every way a secret store can say no,
    /// because there is one thing to do about any of them.
    private func refusal<T>(_ work: () throws -> T) throws -> T {
        do {
            return try work()
        } catch {
            throw SecretStoreError.Refused(reason: "\(error)")
        }
    }
}
