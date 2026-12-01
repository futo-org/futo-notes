#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// A change of text size or Bold Text is never dropped: while a composition or an engine
    /// job holds the note it waits, and runs the moment that ends; a size and a weight change
    /// arriving together are one restyle.
    @Suite @MainActor
    struct TextFirstTextAppearanceTests {
        @Test func aChangeDuringACompositionWaitsAndRunsAfterIt() async {
            let h = TextFirstHarness("hello\n\nworld", focused: false)
            let controller = h.controller
            controller.engineComposing = true
            controller.textAppearanceChanged()
            // Well past the old five-second poll's first attempts: still waiting.
            try? await Task.sleep(nanoseconds: 300_000_000)
            #expect(controller.appearance.pending)
            controller.engineComposing = false
            #expect(await h.until { !controller.appearance.pending })
        }

        @Test func aChangeDuringAnEngineJobWaitsAndRunsAfterIt() async {
            let h = TextFirstHarness("hello\n\nworld", focused: false)
            let controller = h.controller
            controller.engineJobs = 1
            controller.textAppearanceChanged()
            try? await Task.sleep(nanoseconds: 300_000_000)
            #expect(controller.appearance.pending)
            controller.engineJobs = 0
            #expect(await h.until { !controller.appearance.pending })
        }

        @Test func aSizeAndAWeightNotificationTogetherAreOneRestyle() async {
            let h = TextFirstHarness("hello\n\nworld", focused: false)
            let controller = h.controller
            controller.textAppearanceChanged()
            controller.textAppearanceChanged()
            #expect(controller.appearance.pending)
            #expect(await h.until { !controller.appearance.pending })
            #expect(!controller.appearance.scheduled)
        }

        @Test func theViewportPassOfALongNoteKeepsACodeBlockLanguage() {
            // Over the first slice, so the viewport pass is the one that restyles it.
            let filler = String(repeating: "A line of plain text to fill the note.\n", count: 400)
            let h = TextFirstHarness(
                "```swift\nlet answer = 42\n```\n\n" + filler, focused: false)
            let controller = h.controller
            #expect(controller.mirrorLength > 6_000)
            #expect(h.block(atLineStartingWith: "let answer")?.codeLanguage == "swift")
            controller.restyleProgressively(from: 0, to: controller.mirrorLength)
            // Before any slice has run: the window styled at once carries the label.
            #expect(h.block(atLineStartingWith: "let answer")?.codeLanguage == "swift")
        }
    }
#endif
