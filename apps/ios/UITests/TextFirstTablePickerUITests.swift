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

    /// Tap Table, then close the picker with Table again and with Cancel (on iPhone the system
    /// keyboard comes back each time; on iPad it never went), then Add a table.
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

    /// iPad only, with the on-screen keyboard floating where it would cover the Table button's
    /// popover (it draws above the app; a floating keyboard starts in the middle, low down):
    /// the popover sits just above it and the keyboard stays up. Cancel and a tap outside
    /// leave typing going to the note.
    @MainActor
    func testThePickerStaysClearOfAFloatingKeyboard() throws {
        try XCTSkipUnless(isPad, "iPad keyboards float")
        let (app, editor, file) = try open(floating: true)
        let keyboard = app.keyboards.firstMatch
        let table = app.buttons["Table"]
        let add = app.buttons["table-picker-add"]
        try XCTSkipUnless(keyboard.exists, "no software keyboard on screen")
        XCTAssertTrue(floats(app), "the keyboard floats")
        // Where the Table button's popover would go (380 wide, kept 10 points inside the
        // window, so pushed left on a narrow iPad): the keyboard is under it.
        let left = min(table.frame.midX - 190, app.windows.firstMatch.frame.maxX - 390)
        // A restored floating keyboard can report its previous frame until it moves.
        // Drag it into the picker's path even when it already appears to be there.
        let frame = keyboard.frame
        let handle = keyboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 1))
            .withOffset(CGVector(dx: 0, dy: 24))
        let targetX = left + (frame.midX < left + 150 ? 210 : 90)
        let target = handle.withOffset(
            CGVector(dx: targetX - frame.midX, dy: table.frame.minY - 140 - frame.maxY))
        handle.press(forDuration: 0.2, thenDragTo: target)
        XCTAssertGreaterThan(keyboard.frame.maxY, table.frame.minY - 346, "under the popover")
        XCTAssertTrue(
            keyboard.frame.maxX > left && keyboard.frame.minX < left + 380,
            "under the popover: \(keyboard.frame), from x \(left)")
        shot(app, "floating-keyboard")
        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        let popover = app.popovers.firstMatch
        XCTAssertTrue(keyboard.exists, "the keyboard stays up")
        // XCUITest reports only the keys. The suggestion bar above them measures
        // 44 points on iPadOS 26.5 and 100 on iPadOS 27.2.
        let suggestionBar: CGFloat
        if #available(iOS 27, *) { suggestionBar = 100 } else { suggestionBar = 44 }
        let k = keyboard.frame.inset(
            by: UIEdgeInsets(top: -suggestionBar, left: 0, bottom: 0, right: 0))
        let p = popover.frame
        XCTAssertFalse(p.intersects(k), "the keyboard covers the picker: \(p), \(k)")
        // Against the keyboard: above it (from a fresh simulator's spot), or beside it; not
        // on the Table button, which it would end just above.
        let near = { (gap: CGFloat) in gap > -1 && gap < 40 }
        XCTAssertTrue(
            near(k.minY - p.maxY) || near(k.minX - p.maxX) || near(p.minX - k.maxX),
            "against the keyboard: \(p), \(k)")
        XCTAssertLessThan(p.maxY, table.frame.minY - 10, "off the Table button")
        shot(app, "floating-picker")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10))
        app.typeText("Q")
        XCTAssertTrue(saved(file) { $0.contains("Q") }, "typing after Cancel goes to the note")
        table.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        editor.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)).tap()
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "a tap outside closes it")
        XCTAssertTrue(keyboard.exists, "the keyboard stays up")
        app.typeText("Z")
        XCTAssertTrue(saved(file) { $0.contains("Z") }, "typing after a tap outside")
        cycle(app, file, "floating")
    }

    /// A floating keyboard is under half the window's width (334 points). Not the editor's
    /// bottom-edge rule: XCUITest reports a docked keyboard's frame short of the window's bottom.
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
