import Foundation

extension HostedSetupModel {
    /// Issues a new recovery key, which replaces the old one at once, and
    /// lands on the same save screen the wizard uses. Rust keeps the new key in
    /// the Keychain until it is confirmed saved, so the step read shows it.
    func newRecoveryKey() async {
        await step { setup in
            try await setup.newRecoveryKey()
            try await self.readStep(setup)
        }
    }

    func copyRecoveryKey() {
        guard let recoveryKey else { return }
        shell.copyToPasteboard(recoveryKey)
        shell.announce(LocalizedMessage("sync.hosted.recoveryKey.copied"))
    }

    func shareRecoveryKey() {
        guard let recoveryKey else { return }
        shell.share(recoveryKey)
    }

    /// "I saved my recovery key", then Continue: Rust forgets the key, so
    /// nothing can show it again, and the step read moves on — to `ready` after
    /// a new vault, which is what starts its first sync.
    func confirmRecoveryKeySaved() async {
        await step { setup in
            try await setup.confirmRecoveryKeySaved()
            self.recoveryKeySaved = false
            try await self.readStep(setup)
        }
    }

    func unlockWithRecoveryKey(_ typed: String) async {
        await step { setup in
            try await setup.unlockWithRecoveryKey(typed: typed)
            try await self.readStep(setup)
        }
    }

    /// Moves the unlock screen to another door, stopping a live pairing wait on
    /// the way out. A code that is already on the relay cannot be withdrawn, so
    /// leaving abandons it rather than resuming it.
    func chooseDoor(_ door: UnlockDoor) {
        if door == .recoveryKey, !unlockHasRecoveryKey { return }
        if unlockDoor == .scan, door != .scan { cancelPairing() }
        unlockDoor = door
    }
}
