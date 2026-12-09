import Foundation
import Testing

@testable import FutoNotesNative

/// The recovery key the wizard makes a person save, over the stand-in engine:
/// the save screen comes from Rust's step on every read until it is confirmed,
/// a new vault starts syncing only after that, and a vault with no recovery key
/// offers only pairing.
@MainActor
@Suite("Hosted recovery key")
struct HostedRecoveryKeyTests {
    /// Signed in, subscribed, no vault yet: the create-vault step.
    private func freshAccount() -> StandInHostedSetupClient {
        let setup = StandInHostedSetupClient()
        setup.signedIn = true
        setup.entitled = true
        return setup
    }

    private final class Connects {
        var count = 0
    }

    private func wizard(_ setup: StandInHostedSetupClient, connects: Connects = Connects())
        -> HostedSetupModel
    {
        HostedSetupModel(
            makeSetup: { setup },
            shell: SilentHostedSetupShell(),
            signOutEffect: { _ in },
            forgetEffect: { _ in },
            connectEffect: { _ in connects.count += 1 },
            probe: { _ in .hosted(sellsSubscriptions: true) })
    }

    /// The connect runs un-awaited, as on device; wait for it to have run.
    private func settle(_ connects: Connects) async {
        for _ in 0..<100 where connects.count == 0 { await Task.yield() }
    }

    @Test("a new vault shows its recovery key, and syncs only once it is confirmed saved")
    func createThenConfirm() async {
        let setup = freshAccount()
        let connects = Connects()
        let model = wizard(setup, connects: connects)
        await model.load()
        #expect(model.screen == .createVault)

        await model.createVault()
        #expect(model.screen == .recoveryKey)
        #expect(model.recoveryKey == setup.recoveryKey)
        #expect(!model.recoveryKeyReplaced)
        #expect(!model.recoveryKeySaved)
        #expect(!model.settingUp, "the save screen offers no way off it")
        #expect(connects.count == 0)

        await model.confirmRecoveryKeySaved()
        await settle(connects)
        #expect(model.screen == .account)
        #expect(model.recoveryKey == nil)
        #expect(connects.count == 1)
        #expect(setup.pendingRecoveryKey == nil)
    }

    @Test("an unconfirmed key is on screen again the next time the wizard loads")
    func unconfirmedKeyReturns() async {
        let setup = freshAccount()
        await wizard(setup).createVault()

        // A relaunch: a new model over the same Keychain.
        let relaunched = wizard(setup)
        await relaunched.load()
        #expect(relaunched.screen == .recoveryKey)
        #expect(relaunched.recoveryKey == setup.recoveryKey)
    }

    @Test("a new recovery key lands on the save screen saying it replaced the old one")
    func newRecoveryKey() async {
        let setup = freshAccount()
        setup.vaultHasKeyMaterial = true
        setup.deviceHoldsKey = true
        let model = wizard(setup)
        await model.load()
        #expect(model.screen == .account)

        await model.newRecoveryKey()
        #expect(model.screen == .recoveryKey)
        #expect(model.recoveryKey == setup.replacementRecoveryKey)
        #expect(model.recoveryKeyReplaced)

        await model.confirmRecoveryKeySaved()
        #expect(model.screen == .account)
        #expect(!model.recoveryKeyReplaced)
    }

    @Test("unlocking opens on the scan door, which shows nothing until asked")
    func scanIsTheDefaultDoor() async {
        let setup = freshAccount()
        setup.vaultHasKeyMaterial = true
        let model = wizard(setup)
        await model.load()
        #expect(model.screen == .unlock)
        #expect(model.unlockDoor == .scan)
        #expect(model.unlockHasRecoveryKey)
        #expect(!setup.calls.contains("beginPairing"))
    }

    @Test("a vault without a recovery key offers only pairing")
    func noRecoveryKeyOnlyPairs() async {
        let setup = freshAccount()
        setup.vaultHasKeyMaterial = true
        setup.vaultOpensWithRecoveryKey = false
        let model = wizard(setup)
        await model.load()
        #expect(model.screen == .unlock)
        #expect(!model.unlockHasRecoveryKey)

        model.chooseDoor(.recoveryKey)
        #expect(model.unlockDoor == .scan)
    }
}
