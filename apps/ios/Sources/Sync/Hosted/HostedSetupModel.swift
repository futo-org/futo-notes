import Foundation
import SwiftUI

/// Everything the hosted sync screen renders from, and everything it can do.
///
/// A direct counterpart of the desktop's `createHostedSyncSettings.svelte.ts`,
/// down to the order of the steps, because the two shells render one state
/// machine and should not have two shapes for it.
@MainActor
final class HostedSetupModel: ObservableObject {
    @Published var screen: HostedScreen = .loading
    @Published private(set) var busy = false
    /// The auth sheet is open on a sign-in. Nothing polls: the sheet hands
    /// the redirect back itself.
    @Published var signingIn = false
    @Published var errorMessage: LocalizedMessage?
    /// Where sign-in will happen, so a debug override is never invisible.
    @Published private(set) var serverURL = ""
    @Published private(set) var email = ""
    @Published var billing: BillingStatus?
    /// The account as `GET /api/account` last read it: its region, and a
    /// scheduled deletion.
    @Published var account: Account?
    /// The regions this deployment offers, read when the region step opens.
    @Published var regions: [Region] = []
    /// When a scheduled deletion becomes final (RFC 3339), on the pending-
    /// deletion screen.
    @Published private(set) var purgeAt: String?
    /// On the sign-in screen: this device still holds part of a hosted vault
    /// (a revoked one keeps its key), so "Forget this vault" is offered.
    @Published private(set) var holdsVault = false
    /// The subscription as the App Store sells it, once its product loaded:
    /// the store button stands only beside its price.
    @Published var storeOffer: HostedStoreOffer?
    /// Non-nil only while the save screen is up, read from Rust each time the
    /// step is `saveRecoveryKey`. Rust keeps it in this device's Keychain until
    /// the person confirms saving it, and forgets it then, so once confirmed
    /// nothing can show it again.
    @Published private(set) var recoveryKey: String?
    /// True when the key on that screen replaced one a person already had.
    @Published private(set) var recoveryKeyReplaced = false

    /// The show side of pairing: this device is the new one, drawing a code for
    /// an unlocked device to read.
    @Published var pairing: PairingState = .idle
    /// The payload to draw, straight from Rust. Non-nil only while a live code
    /// is on screen.
    @Published var pairingPayload: String?
    /// RFC 3339, the relay's own deadline — what the countdown describes.
    @Published var pairingExpiresAt: String?

    /// The scan side: this device is the unlocked one, reading someone else's
    /// code.
    @Published var scanPhase: ScanPhase = .closed
    /// The parsed code waiting on a confirmation. Holding one is what makes
    /// Send possible at all; nothing else in this shell can produce one.
    @Published var scannedPairing: (any ScannedPairing)?

    /// Whether the LAST completed cycle's writes were refused, and which way.
    ///
    /// Rust decides it (`futo_notes_sync::WriteRefusal`, projected onto
    /// `SyncSummary.writeRefusal`); `SyncManager` holds the newest answer
    /// because it outlives this screen, and `HostedSyncSections` hands it
    /// over. Never a latch: every completed cycle writes its own answer here,
    /// `nil` included.
    @Published var writeRefusal: WriteRefusal?

    @Published var recoveryKeySaved = false
    /// Which door the unlock screen is showing. Scan first: choosing it mints
    /// nothing until "Show code" is pressed. `private(set)` because leaving
    /// the scan door has to stop a live wait, which a plain binding cannot do.
    @Published var unlockDoor: UnlockDoor = .scan
    /// Whether the vault on the unlock screen opens with a recovery key at all.
    /// One set up by an earlier test version may have only a password
    /// wrapping, and then pairing is the only door.
    @Published private(set) var unlockHasRecoveryKey = true
    @Published var selfHostedOpen = false

    /// The state machine this wizard renders. Deferred to the first step so a
    /// secret store that refuses becomes an on-screen sentence like any other
    /// failure, rather than a view that cannot be built.
    private let makeSetup: () throws -> HostedSetupClientProtocol
    let shell: HostedSetupShell
    /// Signing out needs a handle on this vault to demote what is on disk,
    /// exactly as disconnect does — and, once a hosted session is running, it
    /// must be *that* handle, or the live loop outlives the session it belongs
    /// to. Building it is shell work: the engine is handed one, it does not
    /// make one.
    private let signOutEffect: (HostedSetupClientProtocol) async throws -> Void
    /// "Forget this vault", through the same `SyncManager` as signing out and
    /// for the same reason: Rust demotes this vault and the manager must stop
    /// believing it holds a session.
    private let forgetEffect: (HostedSetupClientProtocol) async throws -> Void
    /// Started the moment this wizard reaches `ready`: the vault is unlocked,
    /// so a sync can run. Every door ends here — a new vault once its recovery
    /// key is confirmed saved, a recovery key, or a paired device — because
    /// all three end with the same two secrets in the same place.
    ///
    /// Run un-awaited, because it is a whole sync cycle and the account card
    /// must not wait on one to appear. Fired once per reached session (see
    /// `connectStarted`), and idempotent beyond that anyway: Rust rebuilds the
    /// same session from the same facts.
    private let connectEffect: (HostedSetupClientProtocol) async -> Void
    /// Stops the running sync without demoting anything: a pending deletion
    /// refuses every sync request until it is restored, so retrying is noise.
    private let suspendEffect: () async -> Void
    /// Ends the session the app still runs once Rust says this device is
    /// signed out — revoked from another device, or its account deleted
    /// there. Left running, the manager still counts itself connected to it,
    /// so the next `ready` skipped its connect: a phone signed out elsewhere
    /// and signed back in to the same account sat on "Not connected" until it
    /// was relaunched.
    private let sessionEndedEffect: () async -> Void
    /// The App Store purchase, restore and subscription screen, when this
    /// build has them; nil in tests that do not buy anything.
    let storePurchase: HostedStorePurchase?
    /// Reads the server's capability document. A parameter only because it is
    /// the one thing `load` does that talks to the network before there is a
    /// state machine to talk through.
    private let probe: (String) async throws -> SignInFlow
    /// Reads what the camera returned. A parameter because a simulator has no
    /// camera, so the string has to be injectable — everything downstream of it
    /// is the same code either way (ADR 0003, decision 12). The live one is
    /// Rust's `complete_pairing`, which parses and nothing else.
    let parseScanned: (HostedSetupClientProtocol, String) throws -> any ScannedPairing
    var setup: HostedSetupClientProtocol?
    /// Whether the connect for the session this wizard is looking at has been
    /// started. Reset when it observes a signed-out device, so signing back in
    /// starts the next session's sync.
    private var connectStarted = false
    /// A delete that answered `ReauthenticationRequired` and is waiting for
    /// the sign-in it asked for; the delete runs again once it completes.
    var deleteAfterSignIn = false

    init(
        makeSetup: @escaping () throws -> HostedSetupClientProtocol,
        shell: HostedSetupShell,
        signOutEffect: @escaping (HostedSetupClientProtocol) async throws -> Void,
        forgetEffect: @escaping (HostedSetupClientProtocol) async throws -> Void,
        connectEffect: @escaping (HostedSetupClientProtocol) async -> Void,
        suspendEffect: @escaping () async -> Void = {},
        sessionEndedEffect: @escaping () async -> Void = {},
        storePurchase: HostedStorePurchase? = nil,
        probe: @escaping (String) async throws -> SignInFlow = { serverUrl in
            try await probeSignInFlow(serverUrl: serverUrl)
        },
        parseScanned: @escaping (HostedSetupClientProtocol, String) throws -> any ScannedPairing = {
            setup, code in
            RustScannedPairing(request: try setup.completePairing(scanned: code), setup: setup)
        }
    ) {
        self.makeSetup = makeSetup
        self.shell = shell
        self.signOutEffect = signOutEffect
        self.forgetEffect = forgetEffect
        self.connectEffect = connectEffect
        self.suspendEffect = suspendEffect
        self.sessionEndedEffect = sessionEndedEffect
        self.storePurchase = storePurchase
        self.probe = probe
        self.parseScanned = parseScanned
    }

    /// "Sync paused, subscribe" once a write has been refused for want of a
    /// subscription, and nothing before that.
    ///
    /// `writeRefusal` is the last cycle's own answer — the 402 the server
    /// actually returned — which arrives the moment the refused cycle ends. It
    /// is the only input on purpose: a lapsed account with a vault unlocks and
    /// reads first, and is told about the subscription when it actually tries
    /// to write (ADR 0014, decision 3). It is not a latch either: the next
    /// cycle replaces it, so subscribing clears the banner on its own.
    ///
    /// Nothing shows before the wizard has finished — which is also what keeps
    /// one account's refusal off the sign-in screen of the next.
    ///
    /// The twin of `hostedBanner.ts` and Android's `HostedSetupModel.banner`
    /// (`hosted-sync-banner-rule` in scripts/drift-registry.json).
    var banner: HostedBanner {
        screen == .account && writeRefusal == .subscriptionRequired ? .syncPaused : .none
    }

    /// Whether hosted sync is still being set up, which is when "Use my own
    /// server" is offered. The account card and its detours are past that.
    var settingUp: Bool {
        switch screen {
        // The save screen offers nothing but saving the key: no way off it.
        case .account, .pendingDeletion, .recoveryKey: return false
        default: return true
        }
    }

    func load() async {
        await step { setup in
            self.serverURL = setup.serverUrl()
            guard case .hosted = try await self.probe(self.serverURL) else {
                // An old deployment, or the hosted name not pointed at one yet.
                // Saying so beats opening a sheet onto a route that is not there.
                self.screen = .unavailable
                return
            }
            try await self.readStep(setup)
        }
    }

    /// No password: Rust makes the vault key and a recovery key, keeps the
    /// recovery key in the Keychain until it is confirmed saved, and the step
    /// read after it lands on the save screen.
    func createVault() async {
        await step { setup in
            try await setup.createVault()
            try await self.readStep(setup)
        }
    }

    /// Called only after the confirmation dialog: the confirmation is a view
    /// modifier on iOS, so the view owns it and this owns what it does.
    ///
    /// Then the auth sheet opens the page that signs the shared web session
    /// out of the FUTO account too: the identity provider has no logout
    /// endpoint, so otherwise the next sign-in would walk straight back in.
    /// The page hands the browser back on this build's scheme, which closes the
    /// sheet. Best-effort — a sheet that fails to present, or a person who
    /// closes it, leaves this device exactly as signed out.
    func signOut() async {
        deleteAfterSignIn = false
        cancelPairing()
        closeScanner()
        await step { setup in
            try await self.signOutEffect(setup)
            self.openAccountPage { try setup.signedOutPage(redirectUri: Self.returnUri) }
            try await self.readStep(setup)
        }
    }

    /// Opens one of the FUTO account's pages in the auth sheet the person signs
    /// in with, so it reaches that web session; the sheet closes when the page
    /// hands the browser back. A page that cannot be built opens nothing.
    func openAccountPage(_ page: () throws -> String) {
        guard let built = try? page(), let url = URL(string: built) else {
            NSLog("[hosted] the FUTO account page could not be built")
            return
        }
        shell.openSignInSheet(url, callbackScheme: Self.callbackScheme) { _ in }
    }

    /// "Forget this vault", after the view's confirmation: Rust forgets this
    /// vault's key, the account it belongs to and every token in one sequence
    /// and demotes its sync state; the notes stay. How a device revoked from
    /// another one — which keeps its key, and so refuses any other account —
    /// signs in to a different account.
    func forgetVault() async {
        await step { setup in
            try await self.forgetEffect(setup)
            try await self.readStep(setup)
        }
    }

    /// Asks Rust which screen we are on, and reads what that screen needs.
    ///
    /// This is the ONLY thing that decides the wizard's position. Nothing here
    /// remembers a step, which is what makes quitting halfway and reopening
    /// land on the right screen rather than on a saved cursor that can
    /// disagree with the server (ADR 0003, decision 3).
    func readStep(_ setup: HostedSetupClientProtocol) async throws {
        let step = try await setup.currentStep()
        // The key is held only while its screen is up.
        if step != .saveRecoveryKey {
            recoveryKey = nil
            recoveryKeyReplaced = false
        }
        switch step {
        case .signIn:
            // Nothing below applies before there is a session, and asking for
            // it would be a round trip that answers "not signed in". A signed-
            // out device also has no session to sync: the next one that reaches
            // `ready` is a new one and starts its own.
            connectStarted = false
            await sessionEndedEffect()
            email = ""
            billing = nil
            account = nil
            purgeAt = nil
            holdsVault = try await setup.holdsVault()
            screen = .signIn
            return
        case .pendingDeletion(let purgeAt):
            // Every sync request is refused until the account is restored, so
            // the running session stops rather than retrying into a 403. The
            // next `ready` starts a fresh one.
            self.purgeAt = purgeAt
            email = setup.session()?.email ?? ""
            billing = nil
            screen = .pendingDeletion
            connectStarted = false
            await suspendEffect()
            return
        case .chooseRegion:
            email = setup.session()?.email ?? ""
            regions = try await setup.regions()
            screen = .chooseRegion
            return
        case .subscribe: screen = .subscribe
        case .createVault: screen = .createVault
        case .saveRecoveryKey:
            guard let toSave = try await setup.recoveryKeyToSave() else {
                // Confirmed or replaced between the two reads: ask again.
                try await readStep(setup)
                return
            }
            if screen != .recoveryKey { recoveryKeySaved = false }
            recoveryKey = toSave.recoveryKey
            recoveryKeyReplaced = toSave.replacesOld
            screen = .recoveryKey
        case .unlock(let hasRecoveryKey):
            unlockHasRecoveryKey = hasRecoveryKey
            if !hasRecoveryKey, unlockDoor == .recoveryKey { unlockDoor = .scan }
            screen = .unlock
        case .ready: screen = .account
        }
        email = setup.session()?.email ?? ""
        billing = try await setup.billingStatus()
        // The subscribe step and the paused-sync banner sell with the price
        // beside the button.
        await loadStoreOffer()
        if screen == .account {
            account = try? await setup.account()
            startConnect(setup)
        }
    }

    /// The end of the wizard is a running sync, not a set-up vault that sits
    /// there. Started once per reached session — the first read that lands on
    /// `ready`, which is also the read every door ends with — and left to run
    /// on its own, because a sync cycle is not something the account card
    /// should wait behind.
    private func startConnect(_ setup: HostedSetupClientProtocol) {
        if connectStarted { return }
        connectStarted = true
        Task { [weak self] in
            await self?.connectEffect(setup)
            await self?.refreshBilling()
        }
    }

    /// Re-reads the account after that first cycle, so the usage on the card is
    /// what this vault now weighs rather than what it weighed before anything
    /// had been uploaded. A read that fails leaves the card as it was: the
    /// figure on it is stale, not wrong, and blanking it would say less.
    private func refreshBilling() async {
        guard let setup, screen == .account else { return }
        if let status = try? await setup.billingStatus() { billing = status }
    }

    /// Runs one step, reporting whatever it fails with as a sentence. Nothing
    /// else here catches, so no failure can leave the screen busy forever.
    func step(_ work: (HostedSetupClientProtocol) async throws -> Void) async {
        if busy { return }
        busy = true
        errorMessage = nil
        do {
            let setup = try self.setup ?? makeSetup()
            self.setup = setup
            try await work(setup)
        } catch {
            NSLog("[hosted] step failed: %@", "\(error)")
            errorMessage = hostedErrorMessage(error)
        }
        busy = false
    }
}
