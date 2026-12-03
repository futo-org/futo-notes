#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The block drag's live preview at its edges (#448 review): a gap the layout opens under a
    /// still finger, landings of a line that starts with a photo, of a subtree running below the
    /// screen and beside an empty last task, the gap judged against blocks still sliding, the
    /// hand-over while sliding home, a capped card's drawing, an image decoding at its
    /// placeholder's height, a small photo's line in the gap, and a landing interrupted.
    @Suite @MainActor
    struct TextFirstBlockReflowEdgeTests {
        @Test func aSubtreeRunningBelowTheScreenLandsWhole() async throws {
            let children = (1...60).map { "  - child \($0)" }.joined(separator: "\n")
            let h = TextFirstHarness("intro\nalpha\n- top\n\(children)\nafter", focused: false)
            let drag = try begin(h, at: h.point(line: 2))
            #expect(drag.lift.block.length > 400, "the item lifts with its children")
            drag.follow(h.point(line: 1, fraction: 0.3))
            #expect(drag.slot?.offset == h.lineStarts[1])
        }

        @Test func aCappedCardShowsItsBlock() throws {
            let tall = Array(repeating: "a paragraph taller than the screen", count: 60)
                .joined(separator: " ")
            let h = TextFirstHarness("first\n\(tall)\nlast", focused: false)
            let p = CGPoint(x: 60, y: h.tv.bounds.midY)
            let lift = try #require(h.controller.liftPlan(at: p))
            let card = h.controller.blockCard(lift, finger: p)
            #expect(card.frame.height < lift.frame.height, "capped")
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let image = UIGraphicsImageRenderer(size: card.bounds.size, format: format).image {
                UIColor.white.setFill()
                $0.fill(card.bounds)
                card.layer.render(in: $0.cgContext)
            }
            let ink = TextFirstReflowPixels.ink(
                image.cgImage!, rows: 0..<(card.bounds.height / 2), scale: 1)
            #expect(ink[1] > 0, "the card's top half shows the block's words")
        }

        @Test func aLayoutChangeWhileADropSettlesTakesThePreviewDown() throws {
            let h = TextFirstHarness("alpha\nbravo\ncharlie\ndelta", focused: false)
            let drag = try begin(h, at: h.point(line: 0))
            drag.follow(h.point(line: 2, fraction: 0.6))
            let preview = try #require(drag.preview)
            h.controller.endBlockDrag(dropping: true)
            #expect(preview.curtain.superview != nil, "settling")
            h.window.frame.size = CGSize(width: 800, height: 390)
            h.tv.frame = h.window.bounds
            h.tv.layoutIfNeeded()
            #expect(preview.curtain.superview == nil)
            #expect(h.controller.liftPlan(at: h.point(line: 0)) != nil, "lifts again at once")
        }

        // MARK: helpers

        private func begin(_ h: TextFirstHarness, at p: CGPoint) throws -> TextFirstBlockDrag {
            #expect(h.controller.liftShouldBegin(at: p))
            h.controller.beginBlockDrag(at: p)
            return try #require(h.controller.blockDrag)
        }
    }
#endif
