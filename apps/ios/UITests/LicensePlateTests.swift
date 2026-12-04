import StoreKit
import XCTest

/// The License plate, driven in the real app.
///
/// This is a UI test and not a unit test because what the 2026-09-18 port
/// changed is what the plate PUTS ON SCREEN — an empty well removed, a
/// letterhead that belongs only to a stored license, a reason moved above the
/// button it argues for, a Copy control taken away. `licensePlateShape` locks
/// the decisions; only a running app can say they reached the screen.
///
/// It is also, on this machine, the only way to drive the plate at all: an
/// Xcode 27 install with no Simulator.app has no window for `axe tap` to tap
/// into, while XCUITest injects events into the app process and works normally.
///
/// The three attachments are the screenshots a human would otherwise take by
/// hand — Unlicensed, the coin burst in flight, and the settled Licensed card.
final class LicensePlateTests: XCTestCase {
    /// The staging-signed pair, straight out of `LicenseFixture` — the same
    /// file the unit tests use, compiled into this target by `project.yml` so
    /// there is no UI-test copy of it to keep in step.
    private var deepLink: URL { URL(string: LicenseFixture.deepLink)! }

    #if DEBUG
        @MainActor
        func testNonUSAndUnknownStorefrontsKeepKeyActivation() {
            for country in ["FRA", "none"] {
                let app = makeIsolatedApplication()
                app.launchArguments += ["-FUTOLicenseStorefront", country]
                app.launch()
                let settings = app.buttons["nav-settings"]
                XCTAssertTrue(settings.waitForExistence(timeout: 20))
                settings.tap()

                let remove = app.buttons["license-remove"]
                if remove.waitForExistence(timeout: 5) { remove.tap() }

                let explanation = app.staticTexts["license-explanation"]
                XCTAssertTrue(explanation.waitForExistence(timeout: 10))
                XCTAssertEqual(
                    explanation.label,
                    "Have a FUTO Notes license? Enter your key to activate it on this device.")
                XCTAssertFalse(app.staticTexts["license-headline"].exists)
                XCTAssertFalse(app.buttons["license-buy"].exists)
                XCTAssertFalse(app.buttons["license-renew"].exists)
                XCTAssertFalse(app.buttons["license-lost-key"].exists)
                XCTAssertTrue(app.buttons["license-enter-key"].exists)

                XCUIDevice.shared.system.open(deepLink)
                XCTAssertTrue(app.buttons["license-remove"].waitForExistence(timeout: 15))
                app.terminate()
            }
        }

        @MainActor
        func testUnlicensedIsAnAskAndActivatingItMakesACard() {
            let app = makeIsolatedApplication()
            app.launchArguments += ["-FUTOLicenseStorefront", "USA"]
            app.launch()

            let settings = app.buttons["nav-settings"]
            XCTAssertTrue(settings.waitForExistence(timeout: 20))
            settings.tap()
            XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 10))

            // `makeIsolatedApplication` isolates the vault, not `UserDefaults` —
            // which is where the license lives, and which survives a run. A pooled
            // simulator can therefore arrive already licensed from somebody else's
            // session, so start by putting it back to Unlicensed. Remove exists for
            // exactly this (docs/spec/license.md: "for testing and device
            // hand-off"), and tapping it here also proves it works.
            let remove = app.buttons["license-remove"]
            if remove.waitForExistence(timeout: 10) { remove.tap() }

            // ── Unlicensed: an ask, not a card ──────────────────────────────────
            let headline = app.staticTexts["license-headline"]
            XCTAssertTrue(headline.waitForExistence(timeout: 10), "the ask never appeared")
            // No empty well — an empty circle read as something that had failed to
            // load rather than as "no license".
            XCTAssertFalse(app.images["license-well"].exists, "Unlicensed reserved a well")
            // No letterhead: the badge belongs to a card, and this state has none.
            XCTAssertFalse(app.staticTexts["license-status"].exists, "Unlicensed wore a badge")
            // No ledger: one blank Key row is the same void the well was.
            XCTAssertFalse(app.buttons["license-key-masked"].exists, "Unlicensed had a key row")

            // The reason sits ABOVE the button it argues for. Source order proves
            // nothing, so this reads the two frames.
            let reason = app.staticTexts["license-explanation"]
            let buy = app.buttons["license-buy"]
            XCTAssertTrue(reason.exists && buy.exists)
            XCTAssertLessThan(
                reason.frame.minY, buy.frame.minY,
                "the mission paragraph must sit above Buy, not under it")
            XCTAssertTrue(app.buttons["license-enter-key"].exists)
            XCTAssertTrue(app.buttons["license-lost-key"].exists)
            attach(app, named: "unlicensed")

            buy.tap()
            let browser = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
            XCTAssertTrue(browser.wait(for: .runningForeground, timeout: 15))
            app.activate()

            // ── Activation: the OS hands over the link, exactly as FUTOpay's
            //    activate-redirect page does after a purchase ──────────────────────
            XCUIDevice.shared.system.open(deepLink)

            // The Buy was the License card's, not the icon picker's, so activating
            // lands on the card with the toast alone: the picker only opens after a
            // Buy from the picker (docs/spec/license/deep-link.md).
            let masked = app.buttons["license-key-masked"]
            XCTAssertTrue(
                masked.waitForExistence(timeout: 15), "the link did not license the device")
            XCTAssertTrue(
                app.staticTexts.matching(identifier: "License activated").firstMatch
                    .waitForExistence(timeout: 15), "the activation toast never showed")
            XCTAssertFalse(
                app.navigationBars["App icon"].exists, "a card Buy landed on the icon picker")
            // The burst is a decorative canvas with nothing in the accessibility
            // tree, by design — these catch it mid-flight for the attachments. Two
            // of them, a second apart: one frame cannot tell a burst in flight from
            // a burst that never moved, which is exactly the bug the first version
            // of the iOS shower had.
            attach(app, named: "activation-burst")
            RunLoop.current.run(until: Date().addingTimeInterval(1))
            attach(app, named: "activation-burst-later")

            // ── Licensed: the coin, the letterhead, and Key as the whole ledger ──
            XCTAssertTrue(app.images["license-well"].exists, "the coin's well is missing")
            XCTAssertFalse(app.staticTexts["license-status"].exists, "Licensed wore a badge")
            XCTAssertTrue(app.buttons["license-remove"].exists)
            XCTAssertFalse(app.buttons["license-buy"].exists)
            // "Licensed since" and "Term" are gone as ROWS. `licenseCardModel` still
            // returns both — it is shared law across the three shells — so what is
            // asserted is the screen: neither label reached it.
            XCTAssertFalse(app.staticTexts["Licensed since"].exists)
            XCTAssertFalse(app.staticTexts["Term"].exists)
            XCTAssertFalse(app.staticTexts["Perpetual"].exists)

            // Reveal is a look and nothing more: no Copy control follows it, because
            // a license key should not be one tap from the clipboard.
            masked.tap()
            let revealed = app.staticTexts["license-key-revealed"]
            XCTAssertTrue(revealed.waitForExistence(timeout: 5))
            XCTAssertEqual(revealed.label, LicenseFixture.key)
            XCTAssertFalse(app.buttons["license-key-copy"].exists, "a Copy key control came back")

            // Taking the Copy control away only works if select-and-copy does, so
            // that is asserted rather than assumed: a long press on the revealed
            // key must raise the system edit menu with Copy on it. Desktop and
            // Android both failed this on 2026-09-19 — they had neither the button
            // nor the selection — and the only thing standing between iOS and the
            // same bug is one `.textSelection(.enabled)` modifier, which nothing
            // else would notice the loss of.
            revealed.press(forDuration: 1.2)
            let copyItem = app.menuItems["Copy"]
            XCTAssertTrue(
                copyItem.waitForExistence(timeout: 5),
                "no Copy in the edit menu — the revealed key is not selectable")
            // Put the menu away before the rest of the story taps the plate.
            app.staticTexts["license-key-revealed"].tap()
            XCTAssertFalse(copyItem.waitForExistence(timeout: 2), "the edit menu stayed up")

            // Let the burst finish, so the attachment shows the card it leaves
            // behind rather than coins still in the air.
            RunLoop.current.run(until: Date().addingTimeInterval(4))
            attach(app, named: "licensed")
            // A second look a moment later: the coin is a metal turning on a
            // spindle, and one still frame of it says nothing about whether it is
            // lit or merely showing its dark rim.
            RunLoop.current.run(until: Date().addingTimeInterval(1.2))
            attach(app, named: "licensed-turned")

            // Hand the pooled simulator back the way this test would like to find
            // it: the license is this app's only cross-run state.
            app.buttons["license-remove"].tap()
            XCTAssertTrue(app.staticTexts["license-headline"].waitForExistence(timeout: 10))
        }
    #endif

    @MainActor
    func testUnforcedSurfaceFollowsCurrentStorefront() async {
        let country = await Storefront.current?.countryCode
        let app = makeIsolatedApplication()
        app.launch()
        let settings = app.buttons["nav-settings"]
        XCTAssertTrue(settings.waitForExistence(timeout: 20))
        settings.tap()

        let remove = app.buttons["license-remove"]
        if remove.waitForExistence(timeout: 5) { remove.tap() }

        let explanation = app.staticTexts["license-explanation"]
        XCTAssertTrue(explanation.waitForExistence(timeout: 10))
        if country == "USA" {
            XCTAssertTrue(app.staticTexts["license-headline"].waitForExistence(timeout: 10))
            XCTAssertTrue(app.buttons["license-buy"].exists)
        } else {
            XCTAssertEqual(
                explanation.label,
                "Have a FUTO Notes license? Enter your key to activate it on this device.")
            XCTAssertFalse(app.staticTexts["license-headline"].exists)
            XCTAssertFalse(app.buttons["license-buy"].exists)
        }
    }

    @MainActor
    private func attach(_ app: XCUIApplication, named name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
