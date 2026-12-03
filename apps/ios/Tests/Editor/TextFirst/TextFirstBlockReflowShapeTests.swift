#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The block drag's live preview on notes of unusual shape (#449, !719 review): a row a
    /// photo far taller than the screen keeps, a quote too long to lay out whole, a line TextKit
    /// splits where the engine does not, and the empty last task carried away.
    @Suite @MainActor
    struct TextFirstBlockReflowShapeTests {
        @Test func aLongQuoteIsDrawnApartWhereverTheCopyNeedsIt() throws {
            // Short rows first, then rows ten times as long that still fit one line: the
            // estimate from the first stretch puts the later text far too low.
            let short = (0..<11_000).map { _ in "> a" }
            let long = (0..<1_500).map { "> \($0) a quote line that fits one row" }
            let h = TextFirstHarness(
                "intro\n" + (short + long).joined(separator: "\n") + "\nafter", focused: false)
            let p = h.point(line: 1)
            #expect(h.controller.liftShouldBegin(at: p))
            let block = try #require(h.controller.pendingLift?.block)
            #expect(block.length > TextFirstBlockLayout.whole, "\(block.length)")
            let layout = try #require(
                TextFirstBlockLayout(
                    h.controller.storage, block: block, width: h.tv.textContainer.size.width,
                    drawing: 0, host: h.controller))
            #expect(!layout.exact)
            // A screen's stretch near its foot, as the estimate places it: drawn with text in
            // every part of it, or not at all.
            let painter = TextFirstSlicePainter(textView: h.tv)
            let top = painter.pixel(layout.height * 0.97)
            let rect = CGRect(x: 0, y: top, width: h.tv.bounds.width, height: 600)
            if let image = layout.paint(rect, blockTop: 0, with: painter) {
                let box = TextFirstReflowPixels.ink(image, rows: 0..<600)
                #expect(box[1] - box[0] > Int(0.9 * 600 * painter.scale), "\(box)")
            }
        }
    }
#endif
