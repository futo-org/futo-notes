import Foundation
import Testing

@testable import FutoNotesNative

@MainActor
@Suite("License model")
struct LicenseModelTests {
    @MainActor
    final class Signal {
        private var waiters: [CheckedContinuation<Void, Never>] = []
        private var isSet = false

        func set() {
            isSet = true
            let pending = waiters
            waiters = []
            for continuation in pending { continuation.resume() }
        }

        func wait() async {
            if isSet { return }
            await withCheckedContinuation { continuation in
                if isSet { continuation.resume() } else { waiters.append(continuation) }
            }
        }
    }

    private func model(bundleId: String = LicenseFixture.devBundleId) -> (
        LicenseModel, InMemoryLicenseDefaults
    ) {
        let defaults = InMemoryLicenseDefaults()
        return (
            LicenseModel(storage: LicenseStorage(defaults: defaults), bundleId: bundleId), defaults
        )
    }

    /// The Buy and Lost-your-key links the Settings row opens are the ones the
    /// model builds from ITS bundle id and this platform: a dev build buys on
    /// staging (M3), a release build on production. The URL format itself is
    /// the crate's (`license::contract` tests); this pins the iOS wiring.
    @Test("the model's links carry iOS and follow the build's environment")
    func linksFollowPlatformAndEnvironment() {
        let dev = model(bundleId: LicenseFixture.devBundleId).0.links
        let release = model(bundleId: LicenseFixture.releaseBundleId).0.links

        #expect(dev.buy.hasPrefix("https://staging-pay2.futo.org/"))
        #expect(release.buy.hasPrefix("https://pay2.futo.org/"))
        #expect(dev.buy.contains("platform=ios"))
        #expect(release.buy.contains("platform=ios"))
        #expect(release.support == "mailto:support@futo.tech")
    }

    /// The two Buy buttons are attributed to where the user walked in from
    /// (M4); everything else about the links is shared. The URL format is the
    /// crate's — this pins that each shell surface asks for its own source.
    @Test("the card and the picker sheet carry their own Buy attribution")
    func buyIsAttributedPerSource() {
        let license = model().0

        #expect(license.links.buy.contains("from=license-card"))
        #expect(license.appIconLinks.buy.contains("from=app-icon"))
        #expect(license.links.support == license.appIconLinks.support)
    }

    /// `includes` is Rust's answer for the current `view`, kept in step through
    /// load, activation and removal — never read from anywhere else.
    @Test("includes follows the license through load, activation and removal")
    func includesFollowsTheLicense() async {
        let (license, _) = model()
        #expect(license.includes.isEmpty)

        await license.load()
        #expect(license.includes.isEmpty)

        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(license.includes == [.appIcon])

        license.remove()
        #expect(license.includes.isEmpty)
    }

    /// An activation that includes the app icon asks the shell to land on the
    /// picker, once, and only when the purchase started from the picker's Buy.
    /// Reading a stored license at launch is not an activation.
    @Test("only an activation bought from the picker asks to land on it, and only once")
    func activationRequestsTheLanding() async {
        let defaults = InMemoryLicenseDefaults()
        LicenseStorage(defaults: defaults).write(
            LicensePair(key: LicenseFixture.key, activation: LicenseFixture.activation))
        let license = LicenseModel(
            storage: LicenseStorage(defaults: defaults), bundleId: LicenseFixture.devBundleId)

        await license.load()
        #expect(!license.pendingLanding)

        // No Buy before the link, or the card's Buy last: the toast alone.
        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(!license.pendingLanding)
        license.buyStarted(from: .appIconPicker)
        license.buyStarted(from: .licenseCard)
        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(!license.pendingLanding)

        // The picker's Buy is stored, so it survives the app being ended while
        // the buyer is in the browser.
        license.buyStarted(from: .appIconPicker)
        let relaunched = LicenseModel(
            storage: LicenseStorage(defaults: defaults), bundleId: LicenseFixture.devBundleId)
        relaunched.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(relaunched.pendingLanding)
        relaunched.consumeLanding()
        relaunched.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(!relaunched.pendingLanding)

        license.buyStarted(from: .appIconPicker)
        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(license.pendingLanding)

        license.consumeLanding()
        #expect(!license.pendingLanding)

        license.handle(URL(string: "futonotes://license/not-a-key/not-an-activation")!)
        #expect(!license.pendingLanding)
    }

    /// Preferences and RSA verification must stay off the actor that paints the
    /// shell. Construction happens on that actor, so it may retain the storage
    /// handle but cannot read it (M1).
    @Test("construction does not read the stored license on the main actor")
    func constructionDoesNotReadStoredLicense() async {
        let defaults = InMemoryLicenseDefaults()
        LicenseStorage(defaults: defaults).write(
            LicensePair(key: LicenseFixture.key, activation: LicenseFixture.activation))

        let license = LicenseModel(
            storage: LicenseStorage(defaults: defaults), bundleId: LicenseFixture.devBundleId)

        #expect(license.view == nil)
        #expect(!defaults.readOccurredOnMainThread)

        await license.load()

        #expect(license.view?.status == .licensed)
        #expect(license.view?.issuedAtMillis == 1_768_473_000_000)
        #expect(!defaults.readOccurredOnMainThread)
    }

    /// CRITICAL (M3). The same staging license verifies on the `.dev` build and
    /// fails closed on the release build — and the selector is the bundle id,
    /// never a compile profile: both dev apps ship the optimized `release-ffi`
    /// Rust.
    @Test("a staging license is invisible to a release build")
    func stagingLicenseFailsClosedOnRelease() async {
        let defaults = InMemoryLicenseDefaults()
        LicenseStorage(defaults: defaults).write(
            LicensePair(key: LicenseFixture.key, activation: LicenseFixture.activation))

        let release = LicenseModel(
            storage: LicenseStorage(defaults: defaults), bundleId: LicenseFixture.releaseBundleId)

        await release.load()

        #expect(release.view?.status == .unlicensed)
    }

    /// A valid link replaces the stored license without confirmation and shows
    /// one toast. Storing the pair is the shell's only job here — the verdict
    /// arrived already made.
    @Test("a valid deep link stores the pair and announces it once")
    func validDeepLinkStoresAndToasts() {
        let (license, defaults) = model()
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }

        license.handle(URL(string: LicenseFixture.deepLink)!)

        #expect(license.view?.status == .licensed)
        #expect(LicenseStorage(defaults: defaults).read()?.activation == LicenseFixture.activation)
        #expect(messages == ["license.activated"])
    }

    /// A link at a host or path this app does not define is ignored SILENTLY:
    /// no toast, no navigation, nothing stored.
    @Test("an undefined link is ignored silently")
    func undefinedLinkIsSilent() {
        let (license, defaults) = model()
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }

        license.handle(URL(string: "futonotes://settings/open")!)

        #expect(messages.isEmpty)
        #expect(license.view == nil)
        #expect(LicenseStorage(defaults: defaults).read() == nil)
    }

    /// The regression this pins: a launch URL can reach `.onOpenURL` before the
    /// app has wired up the banner, and a toast sent into a `nil` destination
    /// would simply vanish — the link applied, silently. The message is parked
    /// and flushed the moment there is somewhere to put it, exactly once.
    @Test("a cold-start link is announced once the banner exists")
    func coldStartMessageIsParkedUntilThereIsABanner() {
        let (license, _) = model()
        var messages: [String] = []

        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(license.view?.status == .licensed)

        license.showMessage = { messages.append($0.path) }
        #expect(messages == ["license.activated"])

        // Draining is the only read: re-wiring must not replay it.
        license.showMessage = { messages.append($0.path) }
        #expect(messages == ["license.activated"])
    }

    /// A license link that does not verify earns exactly one toast — and the
    /// license already on the device survives it untouched.
    @Test("an invalid license link changes nothing and says so once")
    func invalidLinkKeepsTheStoredLicense() {
        let (license, defaults) = model()
        // Wire the banner up first, and drain the activation message, so the
        // only message this test can see is the one the bad link produces.
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }
        license.handle(URL(string: LicenseFixture.deepLink)!)
        messages.removeAll()

        license.handle(URL(string: "futonotes://license/\(LicenseFixture.key)/v2.bm90.bm90")!)

        #expect(messages == ["license.linkInvalid"])
        #expect(license.view?.status == .licensed)
        #expect(LicenseStorage(defaults: defaults).read()?.activation == LicenseFixture.activation)
    }

    @Test("remove returns the device to unlicensed")
    func removeClearsStorage() {
        let (license, defaults) = model()
        license.handle(URL(string: LicenseFixture.deepLink)!)

        license.remove()

        #expect(license.view?.status == .unlicensed)
        #expect(LicenseStorage(defaults: defaults).read() == nil)
    }

    /// Full reset wipes the license like every other preference (settings.md,
    /// Danger zone) — and does it without a toast, since the user is already
    /// looking at the result of a reset.
    @Test("full reset wipes the stored license")
    func fullResetClearsTheLicense() async throws {
        let (license, defaults) = model()
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }
        license.handle(URL(string: LicenseFixture.deepLink)!)
        messages.removeAll()

        try await performFullReset(
            disconnectSync: {}, resetStore: {}, clearLicense: { license.clearForFullReset() })

        #expect(license.view?.status == .unlicensed)
        #expect(LicenseStorage(defaults: defaults).read() == nil)
        #expect(messages.isEmpty)
    }

    /// The picker's Buy is recorded in the license preferences, so Remove ends
    /// it with the license: a link that arrives afterwards has no Buy before
    /// it and gets the toast alone (license.md § Deep link).
    @Test("remove forgets a Buy started from the picker")
    func removeClearsTheBuyOrigin() {
        let (license, defaults) = model()
        license.buyStarted(from: .appIconPicker)
        #expect(LicenseStorage(defaults: defaults).buyStartedInIconPicker)

        license.remove()

        #expect(!LicenseStorage(defaults: defaults).buyStartedInIconPicker)
        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(!license.pendingLanding)
    }

    @Test("full reset forgets a Buy started from the picker")
    func fullResetClearsTheBuyOrigin() async throws {
        let (license, defaults) = model()
        license.buyStarted(from: .appIconPicker)

        try await performFullReset(
            disconnectSync: {}, resetStore: {}, clearLicense: { license.clearForFullReset() })

        #expect(!LicenseStorage(defaults: defaults).buyStartedInIconPicker)
        license.handle(URL(string: LicenseFixture.deepLink)!)
        #expect(!license.pendingLanding)
    }

    @Test("full reset invalidates an activation already in flight")
    func fullResetInvalidatesPendingActivation() async {
        let defaults = InMemoryLicenseDefaults()
        let started = Signal()
        let release = Signal()
        let pair = LicensePair(key: LicenseFixture.key, activation: LicenseFixture.activation)
        let acceptance = LicenseAcceptance(
            pair: pair,
            view: licenseEvaluate(stored: pair, bundleId: LicenseFixture.devBundleId)
        )
        let license = LicenseModel(
            storage: LicenseStorage(defaults: defaults),
            bundleId: LicenseFixture.devBundleId,
            enterLicenseKey: { _, _ in
                started.set()
                await release.wait()
                return acceptance
            }
        )
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }

        let activation = Task { await license.enterKey("pending") }
        await started.wait()
        license.clearForFullReset()
        release.set()

        #expect(await activation.value == false)
        #expect(license.view?.status == .unlicensed)
        #expect(LicenseStorage(defaults: defaults).read() == nil)
        #expect(messages.isEmpty)
    }

    /// Pasting the pair into the key field is the same workflow as the link,
    /// and it must never touch the network: the activation is already in hand.
    @Test("a pasted key/activation pair activates offline")
    func pastedPairActivates() async {
        let (license, defaults) = model()

        let accepted = await license.enterKey(
            "\(LicenseFixture.key)/\(LicenseFixture.activation)")

        #expect(accepted)
        #expect(license.view?.status == .licensed)
        #expect(LicenseStorage(defaults: defaults).read()?.key == LicenseFixture.key)
    }

    /// Settings' debug toggle carries its own copy of the staging pair; this is
    /// what goes red if that copy is mistyped or misses a re-mint.
    @Test("the debug test license licenses a dev build")
    func debugTestLicenseActivates() async {
        let license = model().0

        await license.activateTestLicense()

        #expect(license.view?.status == .licensed)
    }

    /// Nothing is stored on a failure, so a bad paste leaves whatever was there
    /// alone — and the user is told the key is not valid, never why.
    @Test("an unrecognisable paste stores nothing")
    func rubbishPasteStoresNothing() async {
        let (license, defaults) = model()
        var messages: [String] = []
        license.showMessage = { messages.append($0.path) }

        let accepted = await license.enterKey("not a license at all")

        #expect(!accepted)
        #expect(messages == ["license.keyInvalid"])
        #expect(LicenseStorage(defaults: defaults).read() == nil)
    }
}
