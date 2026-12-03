#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// A block drag while the note scrolls under it (#443): the edge autoscroll's speed, and
    /// where the drop line can land once content that was off screen at the lift is laid out.
    @Suite @MainActor
    struct TextFirstBlockDragScrollTests {
        @Test func theNoteScrollsFasterTheDeeperTheFingerIsInAnEdgeZone() {
            // A 700 pt visible area from y 100: zones are 100..<164 and 736..<800.
            let shown: ClosedRange<CGFloat> = 100...800
            func speed(_ y: CGFloat) -> CGFloat { TextFirstAutoscroll.velocity(at: y, in: shown) }
            // Outside the zones, and on their inner lips, nothing scrolls.
            #expect(speed(450) == 0)
            #expect(speed(164) == 0)
            #expect(speed(736) == 0)
            // Just inside a lip 200 pt/s, half way 800, at the edge and past it 1400; up is
            // negative.
            #expect(abs(speed(163.99) + 200) < 1)
            #expect(speed(132) == -800)
            #expect(speed(100) == -1400)
            #expect(speed(40) == -1400)
            #expect(abs(speed(736.01) - 200) < 1)
            #expect(speed(768) == 800)
            #expect(speed(800) == 1400)
            #expect(speed(900) == 1400)
            // A visible area shorter than two zones: the nearer edge wins.
            let short: ClosedRange<CGFloat> = 0...100
            #expect(TextFirstAutoscroll.velocity(at: 40, in: short) < 0)
            #expect(TextFirstAutoscroll.velocity(at: 60, in: short) > 0)
        }

        @Test func oneFrameScrollsAtMostFiftyMillisecondsOfTravel() {
            #expect(TextFirstAutoscroll.step(800, elapsed: 1.0 / 60) == 800.0 / 60)
            // A frame that came late (a hitch) moves no further than 0.05 s would.
            #expect(TextFirstAutoscroll.step(-1400, elapsed: 0.5) == -70)
            #expect(TextFirstAutoscroll.step(1400, elapsed: 0) == 0)
        }

        @Test func slotsThatScrollIntoViewBecomeTargetsWhereTheyAreLaidOut() throws {
            // Line 200 is far below the screen when line 0 lifts.
            let h = TextFirstHarness(
                (0..<300).map { "line \($0)" }.joined(separator: "\n"), focused: false)
            let starts = h.lineStarts
            var lift = try #require(h.controller.liftPlan(at: h.point(line: 0)))
            #expect(!lift.targets.slots.contains { $0.slot.offset == starts[200] })
            // Scrolled a screen at a time, as the autoscroll goes, until line 200 shows.
            var there = lift.targets
            while !there.slots.contains(where: { $0.slot.offset > starts[201] }) {
                h.tv.contentOffset.y += 600
                h.tv.layoutIfNeeded()
                there = try h.controller.dropTargets(&lift.book)
                try #require(h.tv.contentOffset.y < h.tv.contentSize.height)
            }
            #expect(there.slot(nearest: h.point(line: 200, fraction: 0.2).y)?.slot == slot(200))
            #expect(there.slot(nearest: h.point(line: 200, fraction: 0.8).y)?.slot == slot(201))
            // Scrolled back, the block's own edges and the slots asked for at the lift hold.
            h.tv.contentOffset.y = 0
            h.tv.layoutIfNeeded()
            let back = try h.controller.dropTargets(&lift.book)
            #expect(back.slot(nearest: h.point(line: 0).y) == nil)
            #expect(back.slot(nearest: h.point(line: 2, fraction: 0.2).y)?.slot == slot(2))
            func slot(_ line: Int) -> TextFirstBlockSlot {
                TextFirstBlockSlot(offset: starts[line], end: false)
            }
        }

        @Test func theSlotBookAsksOnlyForWhatIsNewAndKeepsWhatIsNear() {
            // A stand-in engine: a slot every 10 units, both ends of an ask included.
            var asked: [NSRange] = []
            func fetch(_ range: NSRange) -> [TextFirstBlockSlot] {
                asked.append(range)
                return stride(
                    from: (range.location + 9) / 10 * 10, through: NSMaxRange(range), by: 10
                )
                .map { TextFirstBlockSlot(offset: $0, end: false) }
            }
            var book = TextFirstSlotBook(
                offset: 0,
                block: TextFirstLiftedBlock(range: NSRange(location: 0, length: 5), toEnd: false),
                alonePhoto: false, revision: 1)
            book.reach(NSRange(location: 100, length: 100), fetch: fetch)
            // Scrolling down a little asks for the new stretch only, and nothing twice.
            book.reach(NSRange(location: 120, length: 100), fetch: fetch)
            #expect(asked.last == NSRange(location: 200, length: 20))
            #expect(book.slots.map(\.offset) == Array(stride(from: 100, through: 220, by: 10)))
            // Far down, the gap is never asked for, and what is far from the screen is let go.
            book.reach(NSRange(location: 5_000, length: 100), fetch: fetch)
            #expect(asked.last == NSRange(location: 5_000, length: 100))
            #expect(book.slots.first?.offset == 5_000)
            // A long scroll keeps a bounded stretch around the screen.
            for start in stride(from: 5_010, to: 9_000, by: 10) {
                book.reach(NSRange(location: start, length: 100), fetch: fetch)
            }
            #expect(book.slots.count <= 51)
            #expect(book.slots(in: NSRange(location: 8_990, length: 100)).count == 11)
        }

        @Test func aRotationMidDragMeasuresTheTargetsAgain() throws {
            let words = Array(repeating: "wrapping words", count: 24).joined(separator: " ")
            let h = TextFirstHarness("A \(words)\nB \(words)\nC \(words)\nD", focused: false)
            // The drop line's drag (as with Reduce Motion on).
            h.controller.debugReducesMotion = true
            let drag = try begin(h, at: h.point(line: 0))
            let portrait = h.point(line: 2, fraction: 0).y
            h.controller.followBlockDrag(to: CGPoint(x: 60, y: portrait))
            #expect(drag.slot?.offset == h.lineStarts[2])
            // Landscape: the paragraphs wrap to fewer rows and `C` moves up.
            h.window.frame.size = CGSize(width: 800, height: 390)
            h.tv.frame = h.window.bounds
            h.tv.layoutIfNeeded()
            let landscape = h.point(line: 2, fraction: 0).y
            #expect(landscape < portrait - 20)
            h.controller.followBlockDrag(to: CGPoint(x: 60, y: landscape))
            #expect(h.controller.blockDrag === drag)
            #expect(drag.slot?.offset == h.lineStarts[2])
            #expect(drag.dropLine.center.y == landscape)
            #expect(drag.dimmedSource.frame.width == 800)
        }

        @Test func aDragEndsWithNothingMovedWhenItsNoteCloses() throws {
            // Closed (leaving the note, or discarding it), or taken off screen (another note
            // pushed over it) while the finger is still down.
            let leaves: [(TextFirstHarness) -> Void] = [
                { $0.controller.discard() }, { $0.tv.removeFromSuperview() },
            ]
            for leave in leaves {
                let h = TextFirstHarness("one\ntwo\nthree", focused: false)
                let drag = try begin(h, at: h.point(line: 0))
                h.controller.followBlockDrag(to: h.point(line: 2, fraction: 0.8))
                #expect(drag.slot != nil)
                leave(h)
                #expect(h.controller.blockDrag == nil)
                let drawn = [drag.card, drag.dropLine, drag.dimmedSource]
                #expect(drawn.allSatisfy { $0.superview == nil })
                // The finger lifts later, over the drop line it saw.
                h.controller.endBlockDrag(dropping: true)
                #expect(h.source == "one\ntwo\nthree")
            }
        }

        /// Lift what a hold at `p` lifts, as the long-press does at its 340 ms.
        private func begin(_ h: TextFirstHarness, at p: CGPoint) throws -> TextFirstBlockDrag {
            #expect(h.controller.liftShouldBegin(at: p))
            h.controller.beginBlockDrag(at: p)
            return try #require(h.controller.blockDrag)
        }
    }
#endif
