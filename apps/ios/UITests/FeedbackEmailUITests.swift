import XCTest

/// The "doesn't look right" email error is about the address the user sent, so
/// it goes as soon as they edit that address, rather than staying under a
/// corrected one until the next Send.
final class FeedbackEmailUITests: XCTestCase {
    @MainActor
    func testEditingTheEmailClearsItsError() {
        let app = makeIsolatedApplication()
        app.launch()

        let settingsButton = app.buttons["nav-settings"]
        XCTAssertTrue(settingsButton.waitForExistence(timeout: 20))
        settingsButton.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 10))
        let sendFeedback = app.buttons["Send feedback"]
        for _ in 0..<10 where !(sendFeedback.exists && sendFeedback.isHittable) {
            app.swipeUp()
        }
        sendFeedback.tap()

        let message = app.textViews["Feedback"]
        XCTAssertTrue(message.waitForExistence(timeout: 10))
        message.tap()
        message.typeText("Search results look wrong")

        // The address is kept between launches, so start from an empty field.
        let email = app.textFields["Email (optional)"]
        email.tap()
        let kept = (email.value as? String) ?? ""
        email.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: kept.count))
        // Return ends editing, so the keyboard no longer covers Send.
        email.typeText("foo\n")
        app.buttons["Send"].tap()

        let error = app.staticTexts["That email address doesn't look right."]
        XCTAssertTrue(error.waitForExistence(timeout: 5), "a malformed address shows the error")

        email.tap()
        email.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3))
        email.typeText("reader@example.org")
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: error)
        wait(for: [gone], timeout: 5)
    }
}
