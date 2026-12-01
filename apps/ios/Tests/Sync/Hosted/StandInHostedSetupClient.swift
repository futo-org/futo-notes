import Foundation

@testable import FutoNotesNative

/// Rust's `HostedSetup`, as far as anything driving `HostedSetupClientProtocol`
/// can tell.
///
/// The iOS wizard's own scenario coverage moved to Kotlin's
/// `HostedSetupModelTest.kt` (test-reduction lever C, 2026-09-24); this fake
/// survives because `SyncManagerRestoreTests.swift` still needs it to drive
/// `SyncManager` — a second copy of it there would be the same stand-in
/// written twice. Not itself a test.
class StandInHostedSetupClient: HostedSetupClientProtocol {
    var signedIn = false
    var entitled = false
    var vaultHasKeyMaterial = false
    var deviceHoldsKey = false

    var signedInAs = HostedSession(
        userId: "user-1", email: "person@futo.org", name: "Person")
    var checkoutURL = "https://pay.example/checkout"
    var entitlementOutcome: EntitlementOutcome?
    var status: String? = "active"
    var graceUntil: String?
    /// Where the subscription was bought; the web unless a test says otherwise.
    var source: BillingSource = .web
    var storeAccountToken = "token"
    var portalURL = "https://pay.example/portal"
    var recoveryKey = "ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345"

    var pairingCode = PairingCode(
        payload: #"{"futo_notes_pairing":1,"id":"pairing-1"}"#,
        expiresAt: "2099-01-01T00:05:00Z")
    var pairingOutcome: PairingOutcome = .paired
    /// What `awaitPairing` throws instead of answering — the expired and
    /// refused screens are both reached this way.
    var pairingFailure: HostedError?
    /// Hold the wait open so a test can cancel a LIVE one.
    var suspendAwaitPairing = false
    /// True once the held wait is actually suspended — the point from which
    /// canceling it is canceling something real.
    private(set) var waitingForPairing = false
    private var heldPairingWait: CheckedContinuation<PairingOutcome, Error>?
    private var pairingCancelledEarly = false
    private(set) var pairedDeviceNames: [String] = []

    var nextFailure: HostedError?
    var cancelWaitCount = 0
    private(set) var calls: [String] = []

    func serverUrl() -> String { "https://notes-sync.example" }

    func session() -> HostedSession? { signedIn ? signedInAs : nil }

    func beginSignIn(redirectUri: String, reauthenticate: Bool) async throws -> String {
        try record("beginSignIn")
        return "https://accounts.example/authorize"
    }

    func completeSignIn(callbackUrl: String, deviceName: String) async throws -> HostedSession {
        try record("completeSignIn")
        signedIn = true
        return signedInAs
    }

    func cancelSignIn() async throws {
        try record("cancelSignIn")
    }

    var region: Region? = Region(
        id: "us-east", name: "United States", description: "", endpoint: "https://us.example")
    var deletion: AccountDeletion?
    var devices: [DeviceSession] = []

    private var accountNow: Account {
        Account(
            userId: signedInAs.userId, sub: "user_2abc", email: signedInAs.email,
            name: signedInAs.name,
            region: region, deletion: deletion,
            usage: AccountUsage(collections: 0, blobs: 0, storedBytes: 0))
    }

    func regions() async throws -> [Region] {
        try record("regions")
        return [region].compactMap { $0 }
    }
    func account() async throws -> Account {
        try record("account")
        return accountNow
    }
    func chooseRegion(regionId: String) async throws -> Account {
        try record("chooseRegion")
        return accountNow
    }
    func deleteAccount() async throws -> Account {
        try record("deleteAccount")
        deletion = AccountDeletion(
            requestedAt: "2099-01-01T00:00:00Z", purgeAt: "2099-01-31T00:00:00Z")
        return accountNow
    }
    func restoreAccount() async throws -> Account {
        try record("restoreAccount")
        deletion = nil
        return accountNow
    }
    func sessions() async throws -> [DeviceSession] {
        try record("sessions")
        return devices
    }
    func revokeSession(sync: SyncClient, sessionId: String) async throws -> RevokeOutcome {
        try record("revokeSession")
        return .revoked
    }
    /// What the server answers an App Store submission with instead of 2xx.
    var submitFailure: HostedError?
    private(set) var submittedTransactions: [String] = []
    func submitAppStoreTransaction(signedTransaction: String) async throws -> BillingStatus {
        try record("submitAppStoreTransaction")
        submittedTransactions.append(signedTransaction)
        if let submitFailure { throw submitFailure }
        entitled = true
        return try await billingStatus()
    }
    func submitPlayPurchase(productId: String, purchaseToken: String) async throws
        -> BillingStatus
    {
        fatalError("Play is Android's")
    }

    func cancelWait() {
        cancelWaitCount += 1
        guard let held = heldPairingWait else {
            // Canceled before the wait suspended; the next one ends at once.
            pairingCancelledEarly = true
            return
        }
        heldPairingWait = nil
        waitingForPairing = false
        held.resume(returning: .cancelled)
    }

    func beginPairing(deviceName: String) async throws -> PairingCode {
        try record("beginPairing")
        pairedDeviceNames.append(deviceName)
        return pairingCode
    }

    func awaitPairing() async throws -> PairingOutcome {
        try record("awaitPairing")
        if let pairingFailure { throw pairingFailure }
        var outcome = pairingOutcome
        if suspendAwaitPairing {
            if pairingCancelledEarly {
                pairingCancelledEarly = false
                outcome = .cancelled
            } else {
                outcome = try await withCheckedThrowingContinuation { held in
                    heldPairingWait = held
                    waitingForPairing = true
                }
            }
        }
        if case .paired = outcome { deviceHoldsKey = true }
        return outcome
    }

    /// Rust's `PairingRequest` is an opaque handle Swift cannot build —
    /// that is the point of it, and it is why the wizard reaches parsing
    /// through an injected `parseScanned` rather than through this. Nothing
    /// in these tests calls it.
    func completePairing(scanned: String) throws -> PairingRequest {
        try record("completePairing")
        throw HostedError.PairingCodeInvalid
    }

    func confirmPairing(request: PairingRequest) async throws {
        try record("confirmPairing")
    }

    func currentStep() async throws -> SetupStep {
        try record("currentStep")
        if !signedIn { return .signIn }
        if vaultHasKeyMaterial { return deviceHoldsKey ? .ready : .unlock }
        return entitled ? .createVault : .subscribe
    }

    func billingStatus() async throws -> BillingStatus {
        try record("billingStatus")
        return BillingStatus(
            entitled: entitled,
            status: status,
            source: status == nil ? nil : source,
            productId: nil,
            expiresAt: nil,
            graceUntil: graceUntil,
            willRenew: entitled,
            storeAccountToken: storeAccountToken,
            rails: BillingRails(web: true, appStore: true, play: false)
        )
    }

    func billingPortal() async throws -> String {
        try record("billingPortal")
        return portalURL
    }

    func beginCheckout() async throws -> String {
        try record("beginCheckout")
        if entitled { throw HostedError.AlreadySubscribed }
        return checkoutURL
    }

    func awaitEntitled() async throws -> EntitlementOutcome {
        try record("awaitEntitled")
        if let entitlementOutcome { return entitlementOutcome }
        entitled = true
        return .entitled(status: try await billingStatus())
    }

    func createVault(vaultPassword: String) async throws -> String {
        try record("createVault")
        if vaultHasKeyMaterial { throw HostedError.VaultAlreadyExists }
        vaultHasKeyMaterial = true
        deviceHoldsKey = true
        return recoveryKey
    }

    func unlockWithVaultPassword(vaultPassword: String) async throws {
        try record("unlockWithVaultPassword")
        deviceHoldsKey = true
    }

    func unlockWithRecoveryKey(typed: String) async throws {
        try record("unlockWithRecoveryKey")
        deviceHoldsKey = true
    }

    func signOut(sync: SyncClient) async throws {
        try record("signOut")
        signedIn = false
        deviceHoldsKey = false
    }

    func signedOutPage(redirectUri: String?) throws -> String {
        try record("signedOutPage")
        return "\(serverUrl())/account/sign-out"
    }

    func accountPage(sub: String, redirectUri: String?) throws -> String {
        try record("accountPage")
        return "\(serverUrl())/account?sub=\(sub)"
    }

    func holdsVault() async throws -> Bool {
        try record("holdsVault")
        return deviceHoldsKey
    }

    func forgetVault(sync: SyncClient) async throws {
        try record("forgetVault")
        signedIn = false
        deviceHoldsKey = false
    }

    func connectSync(sync: SyncClient) async throws {
        try record("connectSync")
    }

    func hasSavedVault() async throws -> Bool {
        try record("hasSavedVault")
        return signedIn && deviceHoldsKey
    }

    /// The two account-card re-wraps. Both hold the rule the engine holds:
    /// a device that does not have the vault key has nothing to re-wrap,
    /// and neither asks for a current secret.
    var vaultPassword = "a long enough vault password"
    var replacementRecoveryKey = "ZYXW-VTSR-QPNM-KJHG-FEDC-BA98-7654"

    func changeVaultPassword(newPassword: String) async throws {
        try record("changeVaultPassword")
        guard deviceHoldsKey else { throw HostedError.VaultLocked }
        vaultPassword = newPassword
    }

    func newRecoveryKey() async throws -> String {
        try record("newRecoveryKey")
        guard deviceHoldsKey else { throw HostedError.VaultLocked }
        return replacementRecoveryKey
    }

    private func record(_ call: String) throws {
        calls.append(call)
        if let failure = nextFailure {
            nextFailure = nil
            throw failure
        }
    }
}
