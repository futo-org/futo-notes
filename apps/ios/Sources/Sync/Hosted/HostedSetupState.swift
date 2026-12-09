import Foundation

/// Which hosted screen to render.
///
/// Each of Rust's eight `SetupStep`s has one case here: `account` is `ready`,
/// and `recoveryKey` is `saveRecoveryKey`, whose key Rust reads back from this
/// device's Keychain until the person confirms saving it. `loading` and
/// `unavailable` are this shell's own — the moment before Rust has answered,
/// and a server that does not offer hosted sync at all.
enum HostedScreen {
    case loading
    case unavailable
    case signIn
    case pendingDeletion
    case chooseRegion
    case subscribe
    case createVault
    case recoveryKey
    case unlock
    case account
}

/// What the sync screen says when the server would refuse a write. There is
/// no storage quota on the regional service, so there is no "vault is full".
enum HostedBanner {
    case none
    case syncPaused
}

/// The two doors on the unlock screen.
enum UnlockDoor: String, CaseIterable, Identifiable {
    case scan
    case recoveryKey

    var id: String { rawValue }
}

/// What the code THIS device is showing is doing, on the scan door of the
/// unlock screen. Every one of these is Rust's answer rendered; nothing in this
/// shell decides a state. `refused` is the narrower case where the relay will
/// not serve the pairing at all — an ordinary decline reaches us as `expired`,
/// because a person who says no on the other device sends nothing.
enum PairingState {
    case idle
    case waiting
    case received
    case expired
    case refused
}

/// What the scanner is doing on an already-unlocked device.
enum ScanPhase {
    case closed
    /// The camera is live, waiting for a code.
    case scanning
    /// A code was read and parsed; the sheet names the device it came from.
    case confirming
    /// Send was pressed: the vault key is being sealed and posted.
    case sending
    /// The key is on the relay. The other device collects it.
    case sent
}
