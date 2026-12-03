#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The long-press block drag's decisions on a laid-out note: which block a press at a point
    /// lifts (or that it keeps the platform's long-press), which slot a finger at a point drops
    /// it on, and when the drop line reaches a new slot. Nothing lifts while the note is being edited, so the notes
    /// open with the keyboard down.
    @Suite @MainActor
    struct TextFirstBlockDragTests {
        /// The display lines the press at `p` lifts, or nil when it keeps the platform's.
        private func lifted(_ h: TextFirstHarness, at p: CGPoint) -> [Int]? {
            guard let block = h.controller.liftPlan(at: p)?.block else { return nil }
            return h.lineStarts.enumerated().filter {
                $0.element >= block.location && $0.element < NSMaxRange(block)
            }.map(\.offset)
        }

        @Test func aPressRightOfALastEmojiLiftsItsLine() throws {
            // TextKit gives the row's end right of the emoji; one UTF-16 unit back is the middle
            // of its surrogate pair, which the engine cannot read.
            for note in ["first\n\u{1F642}", "first\n\u{1F642}\nlast", "first\nab\u{1F642}"] {
                let h = TextFirstHarness(note, focused: false)
                #expect(lifted(h, at: h.point(line: 1, x: 300)) == [1], "\(note)")
            }
        }

        @Test func aBlockRunningOffScreenLiftsWhatShows() throws {
            // A code block taller than the screen, scrolled so its top is gone.
            let code = (1...80).map { "code \($0)" }.joined(separator: "\n")
            let h = TextFirstHarness("intro\n```\n\(code)\n```\nafter", focused: false)
            h.tv.layoutIfNeeded()
            h.tv.contentOffset.y = 600
            h.tv.layoutIfNeeded()
            let p = CGPoint(x: 60, y: h.tv.bounds.midY)
            let lift = try #require(h.controller.liftPlan(at: p))
            // Every line between `intro` and `after` (the last line).
            #expect(lifted(h, at: p) == Array(1..<(h.lineStarts.count - 1)))
            // The card is the block's part on screen; its top edge is the screen's.
            #expect(lift.frame.minY == h.tv.bounds.minY)
            #expect(lift.frame.maxY <= h.tv.bounds.maxY)
        }

        @Test func aDropLandsOnTheSlotNearestTheFingerAndNeverBesideItself() throws {
            // Lines: 0 one, 1 two, 2 a, 3 b, 4 three. Line 2 lifts its item with `b`; the list
            // takes nothing between its lines, and its own edges are no slot.
            let h = TextFirstHarness("one\ntwo\n- a\n  - b\nthree", focused: false)
            let starts = h.lineStarts
            let targets = try #require(h.controller.liftPlan(at: h.point(line: 2))).targets
            func drop(_ line: Int, _ fraction: CGFloat) -> Int? {
                targets.slot(nearest: h.point(line: line, fraction: fraction).y)?.slot.offset
            }
            let end = h.controller.storage.length
            #expect(drop(0, 0.2) == starts[0])
            #expect(drop(0, 0.8) == starts[1])
            #expect(drop(1, 0.3) == starts[1])
            // Nearer its own top edge, or anywhere over itself: nothing to drop on.
            #expect(drop(1, 0.8) == nil)
            #expect(drop(3, 0.5) == nil)
            #expect(drop(4, 0.3) == nil)
            #expect(drop(4, 0.8) == end)
        }

        @Test func theDropLineTicksOnceForEachNewSlotItReaches() throws {
            // `one` lifts alone; its slots are above `three`, above `four` and the note's end.
            let h = TextFirstHarness("one\ntwo\nthree\nfour", focused: false)
            let start = h.point(line: 0)
            let lift = try #require(h.controller.liftPlan(at: start))
            let drag = TextFirstBlockDrag(lift, at: start, card: UIView(), on: h.tv)
            defer { drag.finish(returning: false) }
            let ticks = [
                h.point(line: 0),  // over itself: no drop line
                h.point(line: 1, fraction: 0.8),  // above `three`
                h.point(line: 1, fraction: 0.9),  // still there
                h.point(line: 2, fraction: 0.8),  // above `four`
                h.point(line: 0),  // back over itself
                h.point(line: 2, fraction: 0.8),  // above `four` again
            ].map { drag.follow($0) }
            #expect(ticks == [false, true, false, true, false, true])
        }

        @Test func anEmptyTaskOnTheLastLineLiftsAndADropAfterItLandsAfterIt() throws {
            // The task is its marker unit alone: the display is `a\nb\n\u{FFFC}`, the boundary
            // above the task is at 4 and the note's end at 5, drawn at the top and the bottom
            // of the task's row.
            let h = TextFirstHarness("a\nb\n- [ ] ", focused: false)
            let task = try #require(h.controller.liftPlan(at: h.point(line: 2)))
            #expect(task.block == NSRange(location: 4, length: 1))
            #expect(task.frame.height > 10)
            #expect(task.frame.contains(CGPoint(x: 60, y: h.point(line: 2).y)))
            // Over its own row it drops nowhere; above `b` it lands there.
            #expect(task.targets.slot(nearest: task.frame.midY) == nil)
            let aboveB = task.targets.slot(nearest: h.point(line: 1, fraction: 0.2).y)
            #expect(aboveB?.slot == TextFirstBlockSlot(offset: 2, end: false))
            // `a` may land above the task or after it, two targets one row apart.
            let a = try #require(h.controller.liftPlan(at: h.point(line: 0)))
            let above = TextFirstBlockSlot(offset: 4, end: false)
            let end = TextFirstBlockSlot(offset: 5, end: true)
            let ys = Dictionary(uniqueKeysWithValues: a.targets.slots.map { ($0.slot, $0.y) })
            let (top, bottom) = (try #require(ys[above]), try #require(ys[end]))
            #expect(top == task.frame.minY && bottom == task.frame.maxY)
            #expect(a.targets.slot(nearest: bottom + 2)?.slot == end)
            #expect(try h.controller.moveBlock(at: a.offset, to: end))
            #expect(try h.controller.session.sourceText() == "b\n- [ ] \na")
            #expect(h.controller.divergences.isEmpty, "\(h.controller.divergences)")
        }

        @Test func aMoveLeavesTheViewWithTheEnginesExactUtf16() throws {
            // Line 0 is precomposed `é`, line 1 decomposed `e` and U+0301: Swift calls the two
            // strings equal, but they are one UTF-16 unit apart. Moving line 0 below line 1
            // swaps them; a view that took them for unchanged would no longer match the engine.
            let h = TextFirstHarness("\u{e9}\ne\u{301}\nz", focused: false)
            let slots = try h.controller.blockSlots(at: 0)
            let above = TextFirstBlockSlot(offset: 5, end: false)
            #expect(slots == [above, TextFirstBlockSlot(offset: 6, end: true)])
            #expect(try h.controller.moveBlock(at: 0, to: above))
            let shown = Array(h.controller.storage.string.utf16)
            #expect(shown == Array("e\u{301}\n\u{e9}\nz".utf16))
            #expect(shown == Array(try h.controller.session.displayText().utf16))
            #expect(h.controller.divergences.isEmpty, "\(h.controller.divergences)")
        }
    }
#endif
