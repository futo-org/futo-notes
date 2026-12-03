#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The block drag's live preview where it can go wrong without care (#449, !719 review):
    /// lines the engine and Foundation split differently, a release that has spent its time,
    /// photos far too tall or loaded off screen, drawings cropped or rebuilt away from their
    /// text, every way a drag ends leaving the note within its scroll, and what stays behind.
    @Suite @MainActor
    struct TextFirstBlockReflowHazardTests {
        private static let lines = (0..<300).map { "line \($0)" }.joined(separator: "\n")

        @Test func aTextFieldWithFocusAnywhereInTheWindowHoldsTheLift() async throws {
            // As the note list's search field does beside the note on a two-page Duo.
            let h = TextFirstHarness("one\ntwo", focused: false)
            #expect(h.controller.mayLift)
            let search = UITextField(frame: CGRect(x: 0, y: 0, width: 100, height: 30))
            h.window.addSubview(search)
            #expect(search.becomeFirstResponder())
            #expect(!h.controller.mayLift)
            search.resignFirstResponder()
            #expect(h.controller.mayLift)
        }
    }
#endif
