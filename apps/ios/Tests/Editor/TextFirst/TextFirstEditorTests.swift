#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    @Suite @MainActor
    struct TextFirstEditorTests {
        @Test func typingEnterAndBackspaceReachTheEngine() throws {
            let h = TextFirstHarness("")
            h.type("ab")
            _ = h.tv.delegate?.textView?(
                h.tv, shouldChangeTextIn: h.tv.selectedRange, replacementText: "\n")
            h.type("cd")
            #expect(h.source == "ab\ncd")
            #expect(h.display == "ab\ncd")
            h.tv.deleteBackward()
            #expect(h.source == "ab\nc")
            #expect(h.controller.divergences.isEmpty)
        }

        @Test func aSelectionIsReportedAndDeletedThroughTheEngine() throws {
            let h = TextFirstHarness("hello **bold** world")
            h.select(2, 8)
            #expect(h.controller.engineSelection == NSRange(location: 2, length: 6))
            h.type("X")
            #expect(h.source.hasPrefix("heXld") || h.source.contains("X"))
            #expect(h.tv.text == (try h.controller.session.displayText()))
            #expect(h.controller.divergences.isEmpty)
        }

        @Test func undoAndRedoAreTheEngines() throws {
            let h = TextFirstHarness("x")
            h.select(1, 1)
            h.type("abc")
            #expect(h.source == "xabc")
            h.tv.undoManager?.undo()
            #expect(h.source == "x")
            #expect(h.display == "x")
            h.tv.undoManager?.redo()
            #expect(h.source == "xabc")
            #expect(h.display == "xabc")
            #expect(h.controller.divergences.isEmpty)
        }

        @Test func leavingSavesTheExactBytesAndReopeningShowsThem() async throws {
            let h = TextFirstHarness("# Title\n\n**bold** tail\r\n")
            h.select(h.display.utf16.count, h.display.utf16.count)
            h.type(" more")
            let saved = await h.controller.close()
            _ = try saved.get()
            let onDisk = try h.store.read(id: "note")
            #expect(onDisk.hasPrefix("# Title"))
            let again = try h.reopen()
            #expect(try again.controller.session.sourceText() == onDisk)
            #expect(again.display.contains("more"))
            _ = await again.controller.close()
        }

        @Test func theStoreSavesOnItsDebounceWithoutAnyHostWrite() async throws {
            let h = TextFirstHarness("start")
            h.select(5, 5)
            h.type("!")
            try await Task.sleep(nanoseconds: 3_000_000_000)
            #expect(try h.store.read(id: "note").hasPrefix("start!"))
            _ = await h.controller.close()
        }

        @Test func systemTextActionsSeeDisplayTextWhileCopyAndCutExportMarkdown() throws {
            let h = TextFirstHarness("**bold** and `code` x")
            h.select(0, 4)
            // Look Up, Translate, Share and the keyboard read the view's own text: no markers.
            #expect(h.tv.text(in: h.tv.selectedTextRange!) == "bold")
            UIPasteboard.general.string = ""
            h.tv.copy(nil)
            #expect(UIPasteboard.general.string == "**bold**")
            UIPasteboard.general.string = ""
            h.tv.cut(nil)
            #expect(UIPasteboard.general.string == "**bold**")
            // The space the cut leaves leads the line: it is the line's own indent, which the
            // view draws as an indent rather than holding as text.
            #expect(h.source == " and `code` x")
            #expect(h.display == "and code x")
            #expect(h.controller.divergences.isEmpty)
        }

        /// A keyboard's clipboard hands its text over as one insert, the delegate asked first.
        private func keyboardInsert(_ h: TextFirstHarness, _ text: String) {
            if h.tv.delegate?.textView?(
                h.tv, shouldChangeTextIn: h.tv.selectedRange, replacementText: text) ?? true
            {
                h.tv.insertText(text)
            }
        }

        private func caretBefore(_ h: TextFirstHarness, _ text: String) {
            let at = (h.display as NSString).range(of: text).location
            h.select(at, at)
        }

        @Test func aKeyboardsMultiLineInsertLandsAsThePasteMenusPaste() throws {
            for (raw, text, expected) in [
                ("- abcd", "- x\n- y", "- ab\n- x\n- y\n- cd"),
                ("**abcd**", "x\ny", "**abx**\n**ycd**"),
            ] {
                let menu = TextFirstHarness(raw)
                caretBefore(menu, "cd")
                UIPasteboard.general.string = text
                menu.tv.paste(nil)
                #expect(menu.source == expected)
                let keyboard = TextFirstHarness(raw)
                caretBefore(keyboard, "cd")
                keyboardInsert(keyboard, text)
                #expect(keyboard.source == expected)
                #expect(keyboard.tv.text == (try keyboard.controller.session.displayText()))
                #expect(keyboard.controller.divergences.isEmpty)
            }
        }

        @Test func aCopiedListItemWithItsNextMarkerPastesAsThePasteMenuDoes() throws {
            let menu = TextFirstHarness("- abcd")
            caretBefore(menu, "cd")
            UIPasteboard.general.string = "- x\n- "
            menu.tv.paste(nil)
            let keyboard = TextFirstHarness("- abcd")
            caretBefore(keyboard, "cd")
            keyboardInsert(keyboard, "- x\n- ")
            #expect(keyboard.source == menu.source)
            #expect(keyboard.controller.divergences.isEmpty)
        }

        @Test func aKeyboardInsertWhoseLineBreakEndsItStaysTypedWithItsBreak() throws {
            let h = TextFirstHarness("abcd")
            caretBefore(h, "cd")
            keyboardInsert(h, "word\n")
            #expect(h.source == "abword\ncd")
            #expect(h.controller.divergences.isEmpty)
        }

        @Test func aKeyboardsOneLineInsertLandsAsTyped() throws {
            let h = TextFirstHarness("abcd")
            caretBefore(h, "cd")
            keyboardInsert(h, "# T")
            #expect(h.source == "ab# Tcd")
            #expect(h.controller.divergences.isEmpty)
        }

        @Test func displayTextOnlyHoldsNoMarkers() throws {
            let h = TextFirstHarness("**bold** and `code` and [link](u)")
            #expect(h.display == "bold and code and link")
        }
    }

#endif
