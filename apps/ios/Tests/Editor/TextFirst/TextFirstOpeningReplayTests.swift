#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// Keys typed while a long note opens take UIKit's real key path (`insertText`,
    /// `deleteBackward`, `replace`): the frozen view never changes, the keys wait, and they replay
    /// at the engine's caret in order, as they would have landed on an editor that opened whole.
    /// Only taps are mapped through earlier edits.
    extension TextFirstOpeningTests {
        /// The keys `act` makes on a view whose engine has not landed equal the same keys on an
        /// editor that opened whole: same display, same source, same caret. The view is unchanged
        /// until the engine lands.
        private func expectOpeningMatchesWhole(
            _ source: String, select: NSRange, _ act: (UITextView) -> Void
        ) throws -> Opening {
            let o = try Opening(source)
            o.tv.selectedRange = select
            let shown = o.tv.text
            act(o.tv)
            #expect(o.tv.text == shown, "UIKit changed the frozen view")
            try o.land()
            let h = TextFirstHarness(source, id: "long")
            h.tv.selectedRange = select
            act(h.tv)
            #expect(o.tv.text == h.tv.text)
            #expect(
                try o.controller.session.sourceText() == (try h.controller.session.sourceText()))
            #expect(o.controller.engineSelection == h.controller.engineSelection)
            return o
        }

        private func typed(_ o: Opening, hasPrefix prefix: String) {
            let text = o.tv.text ?? ""
            #expect(text.hasPrefix(prefix), "view starts \(text.prefix(40).debugDescription)")
        }

        @Test func aTypedKeyThenBackspaceWhileOpeningLeavesTheNoteAsItWas() throws {
            let o = try expectOpeningMatchesWhole(
                Self.note(), select: NSRange(location: 9, length: 0)
            ) { tv in
                tv.insertText("x")
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "Section 0\n\nBody line 0")
        }

        @Test func eachBackspaceWhileOpeningDeletesOneCharacter() throws {
            let o = try expectOpeningMatchesWhole(
                Self.note(), select: NSRange(location: 9, length: 0)
            ) { tv in
                tv.deleteBackward()
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "Section\n\nBody line 0")
        }

        @Test func typeBackspaceTypeWhileOpeningKeepsTheLastKey() throws {
            let o = try expectOpeningMatchesWhole(
                Self.note(), select: NSRange(location: 9, length: 0)
            ) { tv in
                tv.insertText("x")
                tv.deleteBackward()
                tv.insertText("y")
            }
            typed(o, hasPrefix: "Section 0y\n\nBody line 0")
        }

        @Test func keysTypedAtTheStartOfARunOfIdenticalCharactersThenATapLandWhereTheFingerWas()
            throws
        {
            // "aa": type "a" at the start, tap between the original two a's, type "b".
            let o = try Opening("aa\n\n" + Self.note())
            o.tv.insertText("a")
            o.tv.selectedRange = NSRange(location: 1, length: 0)
            o.tv.insertText("b")
            try o.land()
            typed(o, hasPrefix: "aaba\n\nSection 0")
        }

        @Test func aBackspaceAfterTypedLettersBesideAnEmojiDeletesOneLetter() throws {
            let o = try expectOpeningMatchesWhole(
                "\u{1F600}\n\n" + Self.note(), select: NSRange(location: 2, length: 0)
            ) { tv in
                tv.insertText("b")
                tv.insertText("a")
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "\u{1F600}b\n\nSection 0")
        }

        @Test func repeatedBackspacesOverAnEmojiAfterALetterDeleteOneCharacterEach() throws {
            let o = try expectOpeningMatchesWhole(
                "ab\u{1F600}\n\n" + Self.note(), select: NSRange(location: 4, length: 0)
            ) { tv in
                tv.deleteBackward()
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "a\n\nSection 0")
        }

        @Test func aTypedEmojiThenBackspaceIsDeleted() throws {
            let o = try expectOpeningMatchesWhole(
                "x\n\n" + Self.note(), select: NSRange(location: 1, length: 0)
            ) { tv in
                tv.insertText("\u{1F600}")
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "x\n\nSection 0")
        }

        @Test func aBackspaceOverACrlfAfterTypingLeavesNoLoneCarriageReturn() throws {
            let source = "ab\r\ncd\r\n\r\n" + Self.note()
            let o = try expectOpeningMatchesWhole(source, select: NSRange(location: 4, length: 0)) {
                tv in
                tv.insertText("x")
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "ab\r\ncd\r\n")
        }

        @Test func aBackspaceAfterTypingOverASelectionDeletesWhatWasTyped() throws {
            let o = try expectOpeningMatchesWhole(
                "hello world\n\n" + Self.note(), select: NSRange(location: 6, length: 5)
            ) { tv in
                tv.insertText("X")
                tv.deleteBackward()
            }
            typed(o, hasPrefix: "hello \n\nSection 0")
        }

        @Test func aTapAtTheStartOfAReplacedSelectionIsACaretNotASelectionOfWhatReplacedIt() throws
        {
            let o = try Opening("hello world\n\n" + Self.note())
            o.tv.selectedRange = NSRange(location: 6, length: 5)
            o.tv.insertText("X")
            o.tv.selectedRange = NSRange(location: 6, length: 0)
            o.tv.insertText("Y")
            try o.land()
            typed(o, hasPrefix: "hello YX\n\nSection 0")
        }

        @Test func anAutocorrectWhileOpeningNeverChangesTheFrozenViewAndReplays() throws {
            let o = try Opening("teh\n\n" + Self.note())
            let shown = o.tv.text
            let range = try #require(
                o.tv.textRange(
                    from: o.tv.position(from: o.tv.beginningOfDocument, offset: 0)!,
                    to: o.tv.position(from: o.tv.beginningOfDocument, offset: 3)!))
            o.tv.replace(range, withText: "the")
            #expect(o.tv.text == shown)
            try o.land()
            typed(o, hasPrefix: "the\n\nSection 0")
        }

        @Test func aKeyboardsMultiLineInsertWhileOpeningPastesAsTheOpenEditorDoes() throws {
            // A keyboard asks the delegate first, as UIKeyboardImpl does, then inserts.
            let o = try expectOpeningMatchesWhole(
                "**abcd**\n\n" + Self.note(), select: NSRange(location: 2, length: 0)
            ) { tv in
                if tv.delegate?.textView?(
                    tv, shouldChangeTextIn: tv.selectedRange, replacementText: "x\ny") ?? true
                {
                    tv.insertText("x\ny")
                }
            }
            #expect(try o.controller.session.sourceText().hasPrefix("**abx**\n**ycd**\n"))
        }

        /// Only a keyboard's plain insert is pasted on replay: a UIKit replacement keeps the
        /// OS-replacement path it would have taken.
        @Test func aMultiLineReplacementWhileOpeningReplaysAsAReplacement() throws {
            let source = "**teh**\n\n" + Self.note()
            let o = try Opening(source)
            let range = try #require(
                o.tv.textRange(
                    from: o.tv.position(from: o.tv.beginningOfDocument, offset: 0)!,
                    to: o.tv.position(from: o.tv.beginningOfDocument, offset: 3)!))
            o.tv.replace(range, withText: "a\nb")
            try o.land()
            let h = TextFirstHarness(source, id: "long")
            h.controller.report(NSRange(location: 0, length: 3), "a\nb", applied: false)
            let replaced = try h.controller.session.sourceText()
            #expect(try o.controller.session.sourceText() == replaced)
            // A paste would have closed and opened the bold around the break.
            #expect(!replaced.hasPrefix("**a**\n**b**"))
        }

        // MARK: composition (marked text) while opening

        /// A view with "hello" and the caret after it, still opening.
        private func composing() throws -> Opening {
            let o = try Opening("hello\n\n" + Self.note())
            o.tv.selectedRange = NSRange(location: 5, length: 0)
            return o
        }

        @Test func aCompositionCommittedByUnmarkTextWhileOpeningIsKept() throws {
            let o = try composing()
            let shown = o.tv.text
            for step in ["\u{304B}", "\u{304B}\u{306A}", "\u{4EEE}\u{540D}"] {
                o.tv.setMarkedText(
                    step, selectedRange: NSRange(location: step.utf16.count, length: 0))
            }
            o.tv.unmarkText()
            #expect(o.tv.text == shown)
            try o.land()
            typed(o, hasPrefix: "hello\u{4EEE}\u{540D}\n\nSection 0")
        }

        @Test func aCompositionCommittedByInsertTextWhileOpeningIsReplacedNotDoubled() throws {
            let o = try composing()
            o.tv.setMarkedText("ni", selectedRange: NSRange(location: 2, length: 0))
            o.tv.insertText("\u{4F60}")
            try o.land()
            typed(o, hasPrefix: "hello\u{4F60}\n\nSection 0")
        }

        @Test func aCancelledCompositionWhileOpeningLeavesNothing() throws {
            let o = try composing()
            o.tv.setMarkedText("ka", selectedRange: NSRange(location: 2, length: 0))
            o.tv.setMarkedText("", selectedRange: NSRange(location: 0, length: 0))
            o.tv.unmarkText()
            // Only the tap that placed the caret is queued; the cancelled composition left no key.
            #expect(o.controller.openingOps == [.select(NSRange(location: 5, length: 0))])
            try o.land()
            typed(o, hasPrefix: "hello\n\nSection 0")
        }

        @Test func aCompositionStillOpenWhenTheEngineLandsIsCommitted() throws {
            let o = try composing()
            o.tv.setMarkedText("\u{4EEE}\u{540D}", selectedRange: NSRange(location: 2, length: 0))
            try o.land()
            typed(o, hasPrefix: "hello\u{4EEE}\u{540D}\n\nSection 0")
            #expect(o.controller.openingMarked == nil)
        }

        @Test func aCompositionThenKeysKeepsEveryKeyInOrder() throws {
            let o = try composing()
            o.tv.insertText("a")
            o.tv.setMarkedText("\u{4EEE}\u{540D}", selectedRange: NSRange(location: 2, length: 0))
            o.tv.unmarkText()
            o.tv.insertText("b")
            try o.land()
            typed(o, hasPrefix: "helloa\u{4EEE}\u{540D}b\n\nSection 0")
        }

        // MARK: a delete of more than one character

        @Test func aWordSizedDeleteWhileOpeningDeletesTheWordBeforeTheEnginesCaret() throws {
            let o = try Opening("hello world\n\n" + Self.note())
            o.tv.selectedRange = NSRange(location: 11, length: 0)
            o.tv.insertText("s")
            // The keyboard asks the delegate for the word before its (frozen) caret.
            _ = o.tv.delegate?.textView?(
                o.tv, shouldChangeTextIn: NSRange(location: 6, length: 5), replacementText: "")
            try o.land()
            typed(o, hasPrefix: "hello \n\nSection 0")
        }
    }
#endif
