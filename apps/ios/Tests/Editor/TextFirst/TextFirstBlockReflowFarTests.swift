#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The block drag's live preview once the lifted block is far from what shows (#449 review):
    /// what is laid out, which places the gap may open on, how the gap is judged as the note
    /// scrolls, and the copy and the room the block keeps after its own text has scrolled away.
    @Suite @MainActor
    struct TextFirstBlockReflowFarTests {
        private static let lines = (0..<300).map { "line \($0)" }.joined(separator: "\n")

        @Test func aDragFarFromItsBlockLaysOutNothingAtTheNotesStart() async throws {
            let h = TextFirstHarness(Self.lines, focused: false)
            h.tv.contentOffset.y = h.tv.contentSize.height - h.tv.bounds.height
            h.tv.layoutIfNeeded()
            let manager = try #require(h.tv.textLayoutManager)
            manager.invalidateLayout(for: manager.documentRange)
            h.tv.layoutIfNeeded()
            func startLaidOut() -> Bool {
                manager.textLayoutFragment(for: manager.documentRange.location)?.state
                    == .layoutAvailable
            }
            #expect(!startLaidOut(), "only what shows is laid out")
            let drag = try begin(h, at: h.point(line: 290))
            h.controller.followBlockDrag(to: h.point(line: 287))
            // Scrolled up, step by step, until the block is screens below what is laid out.
            for _ in 0..<5 {
                h.tv.contentOffset.y -= h.tv.bounds.height / 2
                h.tv.layoutIfNeeded()
                h.controller.remeasureBlockDrag()
            }
            let laidOut = try #require(h.controller.laidOutRange())
            #expect(NSMaxRange(laidOut) < drag.lift.block.location)
            #expect(drag.preview?.isOpen == true)
            #expect(!startLaidOut(), "the block's place off screen asked for no layout")
            h.controller.endBlockDrag(dropping: false)
        }

        @Test func everyPlaceTheGapMayOpenOnFarFromTheBlockIsASlot() async throws {
            let h = TextFirstHarness(Self.lines, focused: false)
            let drag = try begin(h, at: h.point(line: 3))
            h.controller.followBlockDrag(to: h.point(line: 6))
            let preview = try #require(drag.preview)
            // A line's top exactly at the screen's top, far below the block's place.
            let manager = try #require(h.tv.textLayoutManager)
            let inset = h.tv.textContainerInset.top
            for line in [100, 101, 150] {
                h.tv.contentOffset.y = CGFloat(line) * 24.3
                h.tv.layoutIfNeeded()
                let top = try #require(
                    manager.textLayoutFragment(for: CGPoint(x: 1, y: h.tv.bounds.minY - inset + 1)))
                h.tv.contentOffset.y = inset + top.layoutFragmentFrame.minY
                h.tv.layoutIfNeeded()
                h.controller.remeasureBlockDrag()
                let plan = preview.plan
                for g in plan.positions {
                    #expect(
                        plan.slot(g) != nil,
                        "line \(line): \(g) of \(plan.positions.prefix(4)), home \(plan.home) \(plan.homeShown) source \(plan.source) visible \(h.tv.bounds)"
                    )
                }
            }
            h.controller.endBlockDrag(dropping: false)
        }

        @Test func aBlockTallerThanWhatIsLaidOutTakesItsWholeHeight() async throws {
            // An item with 200 children lifts whole; only the screen and a margin are laid out.
            let children = (1...200).map { "  - child \($0)" }.joined(separator: "\n")
            let h = TextFirstHarness(
                "intro\n- top\n\(children)\nafter\n"
                    + (0..<40).map { "line \($0)" }
                    .joined(separator: "\n"), focused: false)
            let drag = try begin(h, at: h.point(line: 1))
            #expect(drag.lift.block.length > 1500, "the item lifts with its children")
            drag.follow(h.point(line: 0, fraction: 0.3))
            let preview = try #require(drag.preview)
            let room = preview.plan.room
            // Scrolled into its middle: neither edge is laid out, and nothing of it shows.
            h.tv.contentOffset.y += 2400
            h.tv.layoutIfNeeded()
            h.controller.remeasureBlockDrag()
            let visible = h.tv.bounds
            let source = preview.plan.source
            #expect(source.minY <= visible.minY && source.maxY >= visible.maxY, "\(source)")
            #expect(preview.plan.room == room)
            h.controller.endBlockDrag(dropping: false)
            // Its real height, all of it laid out now.
            let manager = try #require(h.tv.textLayoutManager)
            manager.ensureLayout(for: manager.documentRange)
            let height = h.point(line: 202, fraction: 0).y - h.point(line: 1, fraction: 0).y
            #expect(abs(room - height) < 1, "room \(room), the block \(height)")
        }

        // MARK: helpers

        private func begin(_ h: TextFirstHarness, at p: CGPoint) throws -> TextFirstBlockDrag {
            #expect(h.controller.liftShouldBegin(at: p))
            h.controller.beginBlockDrag(at: p)
            return try #require(h.controller.blockDrag)
        }
    }
#endif
