import XCTest

/// The Table button with a real keyboard up: the picker takes the keyboard's place on iPhone and
/// opens in a popover on iPad, where swapping the keyboard crashed inside UIKit (crash #1884,
/// 2.0.7), which no unit test reaches because a test host never presents the system keyboard.
/// Run it on an iPad as well as an iPhone.
final class TextFirstTablePickerUITests: XCTestCase {
    private var shots = 0

    override func tearDown() {
        XCUIDevice.shared.orientation = .portrait
        super.tearDown()
    }

    @MainActor
    private func open(floating: Bool = false) throws -> (XCUIApplication, XCUIElement, URL) {
        let root = URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("text-first-table-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let file = root.appendingPathComponent("tables.md")
        try "top text\n".write(to: file, atomically: true, encoding: .utf8)
        let app = makeIsolatedApplication()
        app.launchEnvironment["FUTO_NOTES_DATA_DIR"] = root.path
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launch()
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "tables"))
            .firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 15))
        row.tap()
        let editor = app.textViews["text-first-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 15))
        editor.tap()  // the keyboard and its toolbar come up
        setKeyboard(floating: floating, app)
        return (app, editor, file)
    }

    /// An iPad simulator keeps a floating keyboard floating across launches and runs: each
    /// test docks or floats it itself (a pinch in or out on the keyboard), so no test inherits
    /// another's. Nothing to do on iPhone or with only a hardware keyboard.
    @MainActor
    private func setKeyboard(floating: Bool, _ app: XCUIApplication) {
        let keyboard = app.keyboards.firstMatch
        guard isPad, keyboard.waitForExistence(timeout: 5) else { return }
        guard floats(app) != floating else { return }
        keyboard.pinch(withScale: floating ? 0.4 : 2.5, velocity: floating ? -2 : 2)
    }

    @MainActor
    private func shot(_ app: XCUIApplication, _ name: String) {
        guard let dir = ProcessInfo.processInfo.environment["FUTO_UI_SHOT_DIR"] else { return }
        shots += 1
        let url = URL(fileURLWithPath: dir).appendingPathComponent("\(name)-\(shots).png")
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    }

    /// Tap Table, then close the picker with Table again and with Cancel (the system keyboard
    /// comes back each time), then Add a table.
    @MainActor
    private func cycle(_ app: XCUIApplication, _ file: URL, _ name: String) {
        let table = app.buttons["Table"]
        let add = app.buttons["table-picker-add"]
        XCTAssertTrue(table.waitForExistence(timeout: 10), "the toolbar's Table button")
        shot(app, "\(name)-keyboard")
        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the picker opened")
        if isPad {
            XCTAssertTrue(app.popovers.firstMatch.exists, "on iPad the picker is a popover")
        }
        shot(app, "\(name)-picker")
        table.tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "Table again closes the picker")
        shot(app, "\(name)-closed")
        XCTAssertEqual(app.state, .runningForeground)
        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        app.buttons["Cancel"].tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "Cancel closes the picker")
        XCTAssertEqual(app.state, .runningForeground)
        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        add.tap()
        XCTAssertTrue(saved(file) { $0.contains("| --- | --- |") }, "the table went in")
        shot(app, "\(name)-added")
        XCTAssertEqual(app.state, .runningForeground)
    }

    @MainActor private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    /// iPad: a tap outside the popover closes it like Cancel, with the note unchanged.
    @MainActor
    func testATapOutsideThePopoverClosesIt() throws {
        try XCTSkipUnless(isPad, "the picker is a popover only on iPad")
        let (app, editor, file) = try open()
        app.buttons["Table"].tap()
        let add = app.buttons["table-picker-add"]
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        editor.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)).tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "the popover closed")
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "top text\n")
        XCTAssertEqual(app.state, .runningForeground)
    }

    @MainActor
    func testTheTableButtonOpensAndClosesThePicker() throws {
        let (app, _, file) = try open()
        cycle(app, file, "portrait")
    }

    @MainActor
    func testTheTableButtonInLandscape() throws {
        XCUIDevice.shared.orientation = .landscapeLeft
        let (app, _, file) = try open()
        cycle(app, file, "landscape")
    }

    /// iPad only, with the on-screen keyboard floating: it would cover the popover, so the
    /// keyboard goes away while the picker is open, and Cancel or a tap outside brings it back.
    @MainActor
    func testAFloatingKeyboardGoesAwayForThePicker() throws {
        try XCTSkipUnless(isPad, "iPad keyboards float")
        let (app, editor, file) = try open(floating: true)
        let keyboard = app.keyboards.firstMatch
        try XCTSkipUnless(keyboard.exists, "no software keyboard on screen")
        XCTAssertTrue(floats(app), "the keyboard floats")
        shot(app, "floating-keyboard")
        let table = app.buttons["Table"]
        let add = app.buttons["table-picker-add"]

        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the picker opened")
        XCTAssertTrue(app.popovers.firstMatch.exists)
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 10), "the keyboard went away")
        shot(app, "floating-picker")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "Cancel closes the picker")
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "the keyboard came back")
        XCTAssertTrue(floats(app), "still floating")
        editor.typeText("X")
        XCTAssertTrue(saved(file) { $0.contains("X") }, "typing goes on in the note")

        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.1)).tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "a tap outside closes it")
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "the keyboard came back")

        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        add.tap()
        XCTAssertTrue(saved(file) { $0.contains("| --- | --- |") }, "the table went in")
        shot(app, "floating-added")
        XCTAssertEqual(app.state, .runningForeground)
    }

    @MainActor
    private func floats(_ app: XCUIApplication) -> Bool {
        let keyboard = app.keyboards.firstMatch
        return keyboard.exists
            && keyboard.frame.width < app.windows.firstMatch.frame.width / 2
    }

    @MainActor
    private func saved(_ file: URL, _ check: @escaping (String) -> Bool) -> Bool {
        let done = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in
                (try? String(contentsOf: file, encoding: .utf8)).map(check) == true
            }, object: nil)
        return XCTWaiter.wait(for: [done], timeout: 10) == .completed
    }

    /// Swaps in quick succession, the first while the keyboard is still coming up, and taps
    /// on the note while the picker is up: the public reports of this UIKit exception need
    /// repeated input-view changes, most with the iPad's keyboard floating.
    @MainActor
    func testRapidTableTaps() throws {
        let (app, editor, _) = try open()
        let table = app.buttons["Table"]
        XCTAssertTrue(table.waitForExistence(timeout: 10))
        for _ in 0..<6 { table.tap() }
        shot(app, "rapid-toggled")
        XCTAssertEqual(app.state, .runningForeground)
        if !app.buttons["table-picker-add"].exists { table.tap() }
        for _ in 0..<3 { editor.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)).tap() }
        for _ in 0..<6 { table.tap() }
        app.buttons["BackButton"].tap()
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "tables")).firstMatch
                .waitForExistence(timeout: 10))
        XCTAssertEqual(app.state, .runningForeground)
    }
}
