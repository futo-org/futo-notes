#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The iPad picker's popover against a floating keyboard, on a 1032 × 1376 window (13"
    /// iPad, portrait) with the toolbar's top at 1300 and the picker 380 × 300: from the
    /// button its picker and arrow cover x 630–1010, y 984–1310; it needs 346 points of
    /// height above the keyboard (arrow and margins) and 426 of width beside it.
    @Suite
    struct TablePopoverPlacementTests {
        let content = CGSize(width: 380, height: 300)
        let button = CGRect(x: 800, y: 1310, width: 40, height: 40)
        let area = CGRect(x: 0, y: 24, width: 1032, height: 1276)

        func place(_ keyboard: CGRect?, button: CGRect? = nil, area: CGRect? = nil)
            -> TablePopoverPlacement
        {
            .place(
                content: content, button: button ?? self.button, keyboard: keyboard,
                area: area ?? self.area)
        }

        func point(_ x: CGFloat, _ y: CGFloat) -> CGRect {
            CGRect(x: x, y: y, width: 0, height: 0)
        }

        @Test func withoutAFloatingKeyboardItPointsAtTheButton() {
            #expect(place(nil) == .init(rect: button, arrows: [.down, .up]))
        }

        @Test func aFloatingKeyboardClearOfTheButtonsPopoverLeavesItThere() {
            let keyboard = CGRect(x: 40, y: 300, width: 334, height: 390)
            #expect(place(keyboard) == .init(rect: button, arrows: [.down, .up]))
            // Within the popover's margin but clear of the picker and its arrow.
            let close = CGRect(x: 600, y: 200, width: 334, height: 780)
            #expect(place(close) == .init(rect: button, arrows: [.down, .up]))
        }

        @Test func overTheButtonsPopoverItSitsAboveTheKeyboard() {
            let keyboard = CGRect(x: 349, y: 823, width: 334, height: 390)  // measured, iPadOS 27.2
            #expect(place(keyboard) == .init(rect: point(516, 823), arrows: .down))
        }

        @Test func withNoRoomAboveItSitsToTheLeft() {
            let keyboard = CGRect(x: 600, y: 210, width: 334, height: 780)
            #expect(place(keyboard) == .init(rect: point(600, 600), arrows: .right))
        }

        @Test func withNoRoomAboveOrLeftItSitsToTheRight() {
            // Landscape-wide: 722 points right of the keyboard, 320 left of it.
            let wide = CGRect(x: 0, y: 24, width: 1376, height: 1276)
            let keyboard = CGRect(x: 320, y: 200, width: 334, height: 800)
            #expect(place(keyboard, area: wide) == .init(rect: point(654, 600), arrows: .left))
        }

        @Test func aShortWindowFitsItBesideTheKeyboard() {
            // 330 points tall: too short above a keyboard, tall enough beside it (320).
            let short = CGRect(x: 0, y: 24, width: 1032, height: 330)
            let low = CGRect(x: 800, y: 364, width: 40, height: 40)
            let keyboard = CGRect(x: 600, y: 24, width: 334, height: 320)
            #expect(
                place(keyboard, button: low, area: short)
                    == .init(rect: point(600, 184), arrows: .right))
        }

        @Test func withRoomOnNoSideItTakesTheTallerOfAboveAndBelow() {
            // A 600-point-wide window: no room beside the keyboard either.
            let narrow = CGRect(x: 0, y: 24, width: 600, height: 1276)
            let middle = CGRect(x: 380, y: 1310, width: 40, height: 40)
            let keyboard = CGRect(x: 133, y: 250, width: 334, height: 800)
            #expect(
                place(keyboard, button: middle, area: narrow)
                    == .init(rect: point(300, 1050), arrows: .up))
            let lower = CGRect(x: 133, y: 300, width: 334, height: 800)
            #expect(
                place(lower, button: middle, area: narrow)
                    == .init(rect: point(300, 300), arrows: .down))
        }
    }
#endif
