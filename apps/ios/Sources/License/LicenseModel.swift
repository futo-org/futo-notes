import Combine
import Foundation
import SwiftUI

/// The iOS shell's license state.
///
/// Read once at launch and updated from the result of each action — never
/// re-verified per render and never per keystroke (M5). Every rule behind it
/// lives in `futo-notes-license` and reaches here through the UniFFI
/// projection: this object owns only storage, the toast path, and the fact
/// that this build is iOS. Mirrors the desktop projection's
/// `src/features/license/license.svelte.ts`.
@MainActor
final class LicenseModel: ObservableObject {
    /// `nil` until [load] has read and evaluated the stored pair off the main
    /// actor. The shell renders immediately and fills this reactively (M1).
    @Published private(set) var view: LicenseView? {
        didSet { deriveFromEvidence() }
    }
    /// This Apple Account owns the App Store-only purchase (ADR-0009). Mirrors
    /// `appStore.owned`; the second of the two facts Rust is asked about.
    @Published private(set) var appStoreOwned = false {
        didSet { deriveFromEvidence() }
    }
    /// The App Store product loaded, so its controls may be offered.
    @Published private(set) var appStoreOffered = false
    /// What everything this device holds includes beyond the card (cosmetic
    /// only — docs/spec/license.md § What a license includes): a Licensed key
    /// and the App Store purchase include the same things. Rust's answer; this
    /// shell only asks. Empty until the license has been evaluated.
    @Published private(set) var includes: Set<LicenseInclusion> = []
    /// Which card to show, Rust's answer. `nil` until the license has been
    /// evaluated.
    @Published private(set) var plate: LicensePlate?
    /// Set when an activation succeeds, the new license includes the app icon,
    /// and the purchase was started from the picker (its Buy, `buyStarted`, or
    /// its Buy in App Store): the shell should land on the picker (settings.md
    /// § Native app icons). The License card's Buy, a restore, or a link with
    /// no Buy before it gets the toast alone. One-shot and never persisted — whoever presents it calls
    /// `consumeLanding()`.
    @Published private(set) var pendingLanding = false
    /// The Buy / Renew and "Lost your key?" destinations, from Rust, so no
    /// shell hardcodes a URL and all three platforms agree. Buy is attributed
    /// to the License card.
    let links: LicenseLinks
    /// The same destinations with Buy attributed to the App icon picker's
    /// sheet (`from=app-icon`).
    let appIconLinks: LicenseLinks
    /// True only while the one activation request is in flight.
    @Published private(set) var busy = false
    /// True while an App Store purchase or restore is in flight.
    @Published private(set) var appStoreBusy = false

    /// How a message reaches the user. Assigned by the app so the license
    /// module never has to know which banner is on screen; the strings are
    /// catalog paths, because copy is `languages/en.json`'s (§5).
    ///
    /// A launch URL can be delivered before the app has wired this up, so a
    /// message produced in that window is *parked* and flushed the moment a
    /// destination exists — the desktop projection parks a cold-start outcome
    /// for the same reason. Draining is the only read, so one link is announced
    /// exactly once.
    var showMessage: ((LocalizedMessage) -> Void)? {
        didSet {
            guard let pending = parkedMessage, let destination = showMessage else { return }
            parkedMessage = nil
            destination(pending)
        }
    }

    private var parkedMessage: LocalizedMessage?

    private let storage: LicenseStorage
    private let bundleId: String
    private let enterLicenseKey: (String, String) async throws -> LicenseAcceptance
    private var stateRevision = 0
    let appStore: LicenseAppStore
    private var appStoreObservers: Set<AnyCancellable> = []

    init(
        storage: LicenseStorage = LicenseStorage(),
        bundleId: String = Bundle.main.bundleIdentifier ?? "",
        enterLicenseKey: @escaping (String, String) async throws -> LicenseAcceptance = {
            input, bundleId in
            try await licenseEnterKey(input: input, bundleId: bundleId)
        },
        // Optional rather than a default instance: a default argument is
        // built in the caller's (nonisolated) context.
        appStore: LicenseAppStore? = nil
    ) {
        self.storage = storage
        self.bundleId = bundleId
        self.enterLicenseKey = enterLicenseKey
        let appStore = appStore ?? LicenseAppStore()
        self.appStore = appStore
        self.view = nil
        self.links = licenseLinks(platform: .ios, bundleId: bundleId, source: .licenseCard)
        self.appIconLinks = licenseLinks(platform: .ios, bundleId: bundleId, source: .appIconPicker)
        appStore.$owned.removeDuplicates().sink { [weak self] in self?.appStoreOwned = $0 }
            .store(in: &appStoreObservers)
        appStore.$offered.removeDuplicates().sink { [weak self] in self?.appStoreOffered = $0 }
            .store(in: &appStoreObservers)
    }

    /// The controls the card and the icon sheet offer, in display order —
    /// Rust's table for this evidence, storefront and build. Empty until the
    /// license has been evaluated.
    func rowActions(linkOut: Bool) -> [LicenseAction] {
        guard let view else { return [] }
        return licenseEvidenceRowActions(
            evidence: LicenseEvidence(key: view.status, appStore: appStoreOwned),
            surface: linkOut ? .linkOut : .keyOnly, appStoreOffered: appStoreOffered)
    }

    /// Every Buy calls this as it starts: the web Buys as they leave for
    /// checkout, Buy in the App Store as its sheet opens. Only the App icon
    /// picker's makes the activation that follows land on the picker; a later
    /// Buy from anywhere replaces it.
    func buyStarted(from source: BuySource) {
        storage.buyStartedInIconPicker = source == .appIconPicker
    }

    /// Buy in the App Store. A completed purchase started from the picker
    /// lands on it exactly like a key activation; Ask to Buy and a cancel say
    /// nothing. A buyer who already had a Licensed key has nothing new to pick.
    /// The purchase never leaves the app, so a completed one spends the mark
    /// it recorded, like an activation does; a pending or cancelled one leaves
    /// it, as an abandoned web checkout does.
    func buyInAppStore(from source: BuySource) async {
        guard !appStoreBusy else { return }
        appStoreBusy = true
        defer { appStoreBusy = false }
        buyStarted(from: source)
        let included = includes.contains(.appIcon)
        guard await appStore.buy() else { return }
        storage.buyStartedInIconPicker = false
        if source == .appIconPicker, !included, includes.contains(.appIcon) {
            pendingLanding = true
        }
    }

    /// Restore Purchases. Says so when the account owns nothing to restore.
    func restorePurchases() async {
        guard !appStoreBusy else { return }
        appStoreBusy = true
        defer { appStoreBusy = false }
        if !(await appStore.restore()) {
            announce(LocalizedMessage("license.appStore.nothingToRestore"))
        }
    }

    /// The one place `includes` and `plate` are derived, so they can never
    /// disagree with the evidence they came from: load, apply, remove, Full
    /// reset and every App Store change land here. One FFI call per change,
    /// never per render.
    private func deriveFromEvidence() {
        guard let view else {
            includes = []
            plate = nil
            return
        }
        let evidence = LicenseEvidence(key: view.status, appStore: appStoreOwned)
        includes = Set(licenseEvidenceIncludes(evidence: evidence))
        plate = licensePlate(evidence: evidence)
    }

    /// Reads preferences and performs RSA verification away from the actor that
    /// paints the shell. A newer action wins if it lands while this is running.
    func load() async {
        let startingRevision = stateRevision
        let storage = storage
        let bundleId = bundleId
        let evaluated = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(
                    returning: licenseEvaluate(stored: storage.read(), bundleId: bundleId))
            }
        }
        guard startingRevision == stateRevision else { return }
        view = evaluated
    }

    /// Recognize the input, activate it if it was a bare key, verify, and store
    /// — one Rust call. The shell never sequences activate-then-verify (§4.6).
    /// Answers whether a license was accepted, so the field can close itself.
    func enterKey(_ input: String) async -> Bool {
        guard !busy else { return false }
        busy = true
        defer { busy = false }
        let startingRevision = stateRevision
        do {
            let acceptance = try await enterLicenseKey(input, bundleId)
            guard startingRevision == stateRevision else { return false }
            apply(acceptance)
            return true
        } catch let error as LicenseError {
            // One outcome, one message. A key the endpoint does not know and a
            // pair that does not verify share "isn't valid": the user is never
            // told which (docs/spec/license.md § Entering a key).
            switch error {
            case .Invalid:
                announce(LocalizedMessage("license.keyInvalid"))
            case .Offline:
                announce(LocalizedMessage("license.offline"))
            }
            return false
        } catch {
            // Not one of the two specified failures — a bug, not a bad key. The
            // user still gets the fail-safe message (nothing was stored), but it
            // must not vanish silently (M11).
            print("[license] unexpected failure entering a key: \(error)")
            announce(LocalizedMessage("license.keyInvalid"))
            return false
        }
    }

    /// One delivered `futonotes://` URL, from a cold start or a running app.
    ///
    /// A URL at any other host or path is ignored **silently** — that verdict
    /// is Rust's, so this method cannot accidentally toast for someone else's
    /// link.
    func handle(_ url: URL) {
        switch licenseHandleDeepLink(url: url.absoluteString, bundleId: bundleId) {
        case .ignored:
            return
        case .accepted(let acceptance):
            apply(acceptance)
        case .rejected:
            // A link that fails says so as a *link*: the user never typed a key.
            announce(LocalizedMessage("license.linkInvalid"))
        }
    }

    /// The presenter calls this when it takes the landing (or decides there is
    /// nowhere to land), so one activation lands exactly once.
    func consumeLanding() {
        pendingLanding = false
    }

    /// Returns the device to Unlicensed. No confirmation — it is reversible by
    /// re-entering the key — and idempotent.
    func remove() {
        storage.clear()
        stateRevision += 1
        pendingLanding = false
        view = licenseEvaluate(stored: nil, bundleId: bundleId)
    }

    /// Wiped by Full reset like every other preference (settings.md, Danger
    /// zone). Deliberately silent: the user is already looking at a reset.
    func clearForFullReset() {
        remove()
    }

    /// Deliver now, or park until there is somewhere to deliver to.
    private func announce(_ message: LocalizedMessage) {
        guard let destination = showMessage else {
            parkedMessage = message
            return
        }
        destination(message)
    }

    private func apply(_ acceptance: LicenseAcceptance) {
        // Storing is the shell's half of the atomic workflow: what Rust
        // accepted is persisted verbatim, and the state it returned is what the
        // row renders — no re-read, no second verdict.
        storage.write(acceptance.pair)
        stateRevision += 1
        view = acceptance.view
        pendingLanding = storage.buyStartedInIconPicker && includes.contains(.appIcon)
        storage.buyStartedInIconPicker = false
        announce(LocalizedMessage("license.activated"))
    }
}

#if DEBUG
    extension LicenseModel {
        /// A real staging license — the pair `LicenseFixture.swift` carries — so
        /// Settings can switch a dev build between Licensed and Unlicensed through
        /// the path a pasted key takes, offline. A release build would reject it:
        /// it verifies against the production key (M3).
        static let testLicense =
            "FN-AB12-CD34-EF56-GH78-JK12-MN34-PQ56-RS78/v2.eyJrZXkiOiJGTi1BQjEyLUNEMzQtRUY1Ni1HSDc4LUpLMTItTU4zNC1QUTU2LVJTNzgiLCJwcm9kdWN0IjoiZnV0by1ub3RlcyIsImlzc3VlZF9hdCI6IjIwMjYtMDEtMTVUMTA6MzA6MDBaIiwiZXhwaXJlc19hdCI6IjIwMjktMDEtMTVUMTA6MzA6MDBaIn0.FGk9lAe8Bh-RumaXsq5guBjWK_CnwZK1UI2qwyiA7_P1j5T-XnX9FJmPZGgaxbALE5vAJO4wqLbJwPduYQMJwQekUfHnh_wo5i4leOzaspS2NlUltCc7kDmB0--BVuWuxU5TWqHfmBop49MFfIZ4zysQ9WSvh8DQ77cJeOv8QI5Sg1y1ThMEeColOxM8QSITNMr3Zo1vAhZxYv4chJw1YQYjop_EAD18L-_oqrlk48v_9EeS-OoQar46Q0hoGR-TKP03TgZs18dVZIeJOZ_k9eQTHaE2vkNXvG59lTDvKyZSKouOJ2rgiyoZV0a65BujEN-rNOyatiauydFjCb2FSw"

        func activateTestLicense() async {
            _ = await enterKey(Self.testLicense)
        }
    }
#endif
