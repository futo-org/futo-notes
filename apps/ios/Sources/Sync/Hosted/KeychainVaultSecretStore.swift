import Foundation

/// Where this device keeps its hosted secrets — the vault key, the session
/// token, the rotating storage refresh token, the sign-in in progress, the
/// vault's account and a recovery key not yet confirmed saved: the iOS
/// Keychain, scoped to one notes root and the hosted server that issued them
/// (`Keychain.Secret.hosted`).
///
/// The engine names the secrets and decides when to read or write them
/// (ADR 0003, decision 4); this only says where they live. A hosted vault has
/// no password, so there is none among them.
///
/// The pending recovery key is opaque engine JSON holding the key itself, so
/// it gets the vault key's protection and is never logged. Its presence is
/// what "not yet confirmed" means; the engine deletes it on confirmation and
/// when it forgets the vault.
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
    /// The hosted server these secrets belong to, as Rust normalizes it
    /// (`hostedServerUrl()`); see `HostedSetupClient.forVault`.
    private let server: String

    init(notesRoot: String, server: String) {
        self.notesRoot = notesRoot
        self.server = server
    }

    private func secret(_ slot: Keychain.HostedSlot) -> Keychain.Secret {
        .hosted(slot, server: server, notesRoot: notesRoot)
    }

    func vaultKey() throws -> Data? {
        let key = try read { try Keychain.kept(secret(.vaultKey)) }
        guard let key, key.count == Keychain.vaultKeyByteCount else {
            if let key {
                NSLog(
                    "[Keychain] stored vault key is \(key.count) bytes, "
                        + "expected \(Keychain.vaultKeyByteCount)")
            }
            return nil
        }
        return key
    }

    func setVaultKey(key: Data) throws {
        guard key.count == Keychain.vaultKeyByteCount else {
            throw SecretStoreError.Refused(reason: "refusing a \(key.count)-byte vault key")
        }
        try write { try Keychain.keep(key, secret(.vaultKey)) }
    }

    func deleteVaultKey() throws {
        try write { try Keychain.forget(secret(.vaultKey)) }
    }

    func sessionToken() throws -> String? {
        try read { try Keychain.keptString(secret(.session)) }
    }

    func setSessionToken(token: String) throws {
        try write { try Keychain.keep(token, secret(.session)) }
    }

    func deleteSessionToken() throws {
        try write { try Keychain.forget(secret(.session)) }
    }

    func storageRefreshToken() throws -> String? {
        try read { try Keychain.keptString(secret(.storageRefreshToken)) }
    }

    func setStorageRefreshToken(token: String) throws {
        try write { try Keychain.keep(token, secret(.storageRefreshToken)) }
    }

    func deleteStorageRefreshToken() throws {
        try write { try Keychain.forget(secret(.storageRefreshToken)) }
    }

    func vaultAccount() throws -> String? {
        try read { try Keychain.keptString(secret(.vaultAccount)) }
    }

    func setVaultAccount(userId: String) throws {
        try write { try Keychain.keep(userId, secret(.vaultAccount)) }
    }

    func deleteVaultAccount() throws {
        try write { try Keychain.forget(secret(.vaultAccount)) }
    }

    func pendingSignIn() throws -> String? {
        try read { try Keychain.keptString(secret(.pendingSignIn)) }
    }

    func setPendingSignIn(pending: String) throws {
        try write { try Keychain.keep(pending, secret(.pendingSignIn)) }
    }

    func deletePendingSignIn() throws {
        try write { try Keychain.forget(secret(.pendingSignIn)) }
    }

    func freshSignIn() throws -> Bool {
        try read { try Keychain.keptString(secret(.freshSignIn)) != nil }
    }

    func setFreshSignIn(due: Bool) throws {
        try write {
            if due {
                try Keychain.keep("1", secret(.freshSignIn))
            } else {
                try Keychain.forget(secret(.freshSignIn))
            }
        }
    }

    func pendingRecoveryKey() throws -> String? {
        try read { try Keychain.keptString(secret(.pendingRecoveryKey)) }
    }

    func setPendingRecoveryKey(pending: String) throws {
        try write { try Keychain.keep(pending, secret(.pendingRecoveryKey)) }
    }

    func deletePendingRecoveryKey() throws {
        try write { try Keychain.forget(secret(.pendingRecoveryKey)) }
    }

    func deleteSyncPassword() throws {
        try refusal { try Keychain.deleteSyncPassword() }
    }

    private func read<T>(_ work: () throws -> T) throws -> T {
        try refusal {
            try adoptLegacyItemsOnce()
            return try work()
        }
    }

    private func write(_ work: () throws -> Void) throws {
        try refusal {
            try adoptLegacyItemsOnce()
            try work()
        }
    }

    /// In a debug build, before the first read or write for this server and
    /// notes root in this process, take over what a dev build kept before
    /// secrets were scoped per server (`Keychain.adoptLegacyHostedItems`).
    /// Once per process, under one lock, because several stores for the same
    /// vault exist at once. A refusal (a locked phone) leaves it to the next
    /// call, and that call fails too rather than answering "nothing stored".
    ///
    /// Never in a release build. Release-config internal builds (TestFlight
    /// from the default branch) also wrote per-vault items, against the
    /// earlier hosted design's staging server; adopting those onto whatever
    /// server this build signs in to would hand one server's tokens and vault
    /// key to another. A release build leaves them where they are, unread.
    private func adoptLegacyItemsOnce() throws {
        #if FUTO_DEBUG_BUILD
            let scope = "\(server)|\(notesRoot)"
            Self.adoption.lock()
            defer { Self.adoption.unlock() }
            guard !Self.adopted.contains(scope) else { return }
            try Keychain.adoptLegacyHostedItems(server: server, notesRoot: notesRoot)
            Self.adopted.insert(scope)
        #endif
    }

    #if FUTO_DEBUG_BUILD
        private static let adoption = NSLock()
        nonisolated(unsafe) private static var adopted: Set<String> = []
    #endif

    /// The engine has one variant for every way a secret store can say no,
    /// because there is one thing to do about any of them.
    private func refusal<T>(_ work: () throws -> T) throws -> T {
        do {
            return try work()
        } catch let error as SecretStoreError {
            throw error
        } catch {
            throw SecretStoreError.Refused(reason: "\(error)")
        }
    }
}

extension HostedSetupClient {
    /// A setup over this vault's Keychain entries for the server this build
    /// signs in to. Rust names the server (`hostedServerUrl()`: the baked
    /// address, or a debug build's override) and both the setup and the
    /// entries are built from that one string, so a secret is only ever read
    /// back by the server that issued it.
    static func forVault(notesRoot: String) throws -> HostedSetupClient {
        let server = hostedServerUrl()
        return try HostedSetupClient.at(
            serverUrl: server,
            secrets: KeychainVaultSecretStore(notesRoot: notesRoot, server: server))
    }
}
