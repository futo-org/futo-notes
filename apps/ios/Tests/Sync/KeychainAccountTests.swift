import Foundation
import Testing

@testable import FutoNotesNative

/// The keychain accounts the sync secrets live under. A keychain item is only
/// findable by the exact `(service, account)` it was written with, so these
/// strings are storage compatibility, not cosmetics.
@Suite("Keychain accounts")
struct KeychainAccountTests {
    @Test("the password keeps the bare account name it has always had")
    func passwordAccountIsUnchanged() {
        // Items written by every shipped version live under this exact string.
        // Changing it strands a user's stored password on upgrade.
        #expect(Keychain.Secret.syncPassword.account == "syncPassword")
    }

    @Test("a hosted secret is scoped by server and notes root, as on desktop")
    func hostedSecretsAreScopedPerServerAndVault() {
        let dev = "/var/mobile/Documents/fake-notes"
        let prod = "/var/mobile/Documents/futo-notes"
        let server = "https://notes.futo.cloud"

        #expect(
            Keychain.Secret.hosted(.vaultKey, server: server, notesRoot: dev).account
                == "vault-key|\(server)|\(dev)")
        #expect(
            Keychain.Secret.hosted(.storageRefreshToken, server: server, notesRoot: dev).account
                == "storage-refresh|\(server)|\(dev)")

        // The debug/production data split (root AGENTS.md M3): a dev build must
        // never reach the production vault's key.
        #expect(
            Keychain.Secret.hosted(.vaultKey, server: server, notesRoot: dev).account
                != Keychain.Secret.hosted(.vaultKey, server: server, notesRoot: prod).account)
        // Nor may another server's.
        #expect(
            Keychain.Secret.hosted(.vaultKey, server: server, notesRoot: dev).account
                != Keychain.Secret.hosted(
                    .vaultKey, server: "http://127.0.0.1:3425", notesRoot: dev
                ).account)
    }

    @Test("the pre-launch per-vault accounts are still recognised, to be adopted")
    func legacyAccountsAreUnchanged() {
        let root = "/var/mobile/Documents/fake-notes"
        #expect(
            Keychain.Secret.legacyHosted(.vaultKey, notesRoot: root).account == "vaultKey:\(root)")
        #expect(
            Keychain.Secret.legacyHosted(.session, notesRoot: root).account
                == "sessionToken:\(root)")
    }

    @Test("no two secrets collide for one vault")
    func secretsDoNotCollide() {
        let root = "/var/mobile/Documents/fake-notes"
        let server = "https://notes.futo.cloud"
        var accounts: Set<String> = [Keychain.Secret.syncPassword.account]
        for slot in Keychain.HostedSlot.allCases {
            accounts.insert(Keychain.Secret.hosted(slot, server: server, notesRoot: root).account)
            accounts.insert(Keychain.Secret.legacyHosted(slot, notesRoot: root).account)
        }
        #expect(accounts.count == 1 + 2 * Keychain.HostedSlot.allCases.count)
    }
}
