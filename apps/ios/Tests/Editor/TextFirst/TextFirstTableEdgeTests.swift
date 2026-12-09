#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// A table's rows are hidden text drawn as cells, so a table that ends the note has no line
    /// after it to tap or type into: a tap in the empty space below it opens one.
    @Suite @MainActor
    struct TextFirstTableEdgeTests {
        static let note = "Some text\n| Name |  |\n| --- | --- |\n| Alice |  |"

        /// A tap as UIKit delivers it: the touch comes down, then the tap ends at once.
        private func tap(_ h: TextFirstHarness, at point: CGPoint) {
            h.controller.touchDown(at: point)
            h.controller.handleTap(TappedAt(point, in: h.tv))
        }

        private func below(_ h: TextFirstHarness) -> CGPoint {
            h.tv.layoutIfNeeded()
            let frame = h.controller.lastFragment()!.layoutFragmentFrame
            return CGPoint(x: 120, y: h.tv.textContainerInset.top + frame.maxY + 60)
        }

        @Test func aTapBelowATableThatEndsTheNoteOpensALineAfterIt() async {
            let h = TextFirstHarness(Self.note)
            let length = h.controller.storage.length
            tap(h, at: below(h))
            #expect(
                await h.until { h.controller.storage.length == length + 1 },
                "\(h.source.debugDescription)")
            #expect(h.tv.selectedRange == NSRange(location: length + 1, length: 0))
            h.type("after")
            #expect(h.source == Self.note + "\nafter")
        }

        /// The report: a cell open, then a tap under the table. The cell closes and the line opens.
        @Test func aTapBelowTheTableWithACellOpenClosesItAndOpensTheLine() async {
            let h = TextFirstHarness(Self.note)
            h.tv.layoutIfNeeded()
            let alice = (h.display as NSString).range(of: "Alice").location
            let hit = h.controller.tableCellHit(atStart: alice)!
            h.controller.openCellEditor(hit)
            #expect(h.controller.cellEditor != nil)
            let length = h.controller.storage.length
            tap(h, at: below(h))
            #expect(
                await h.until { h.controller.storage.length == length + 1 },
                "\(h.display.debugDescription)")
            #expect(h.tv.selectedRange == NSRange(location: length + 1, length: 0))
            #expect(h.controller.cellEditor == nil || h.controller.cellEditor?.isFinished == true)
            h.type("after")
            #expect(h.source == Self.note + "\nafter")
        }

        /// A header-only table ends on its hidden delimiter row; a last row without its closing
        /// pipe gains no row.
        @Test(arguments: ["Top\n| A |\n| --- |", "| a |\n| --- |\n| b"])
        func aTapBelowAHeaderOnlyOrUnclosedTableOpensALineAfterIt(_ note: String) async {
            let h = TextFirstHarness(note)
            let length = h.controller.storage.length
            tap(h, at: below(h))
            #expect(
                await h.until { h.controller.storage.length == length + 1 },
                "\(h.display.debugDescription)")
            h.type("x")
            #expect(h.source == note + "\nx")
        }

        /// Only a tap opens the line: a press held as long as a hold changes nothing.
        @Test func aHoldBelowTheTableOpensNothing() async {
            let h = TextFirstHarness(Self.note)
            let point = below(h)
            h.controller.touchDown(at: point)
            h.controller.touchDownTime -= 0.9
            h.controller.handleTap(TappedAt(point, in: h.tv))
            _ = await h.until(0.5) { false }
            #expect(h.source == Self.note)
        }

        /// A line after the table already takes the tap as any line does: nothing is written.
        @Test func aTableFollowedByALineOpensNothing() {
            let h = TextFirstHarness(Self.note + "\n")
            #expect(!h.controller.tableEndsNote(below: below(h)))
        }
    }
#endif
