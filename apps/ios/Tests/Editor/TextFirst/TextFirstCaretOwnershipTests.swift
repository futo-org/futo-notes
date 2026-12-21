#if DEBUG
    import Foundation
    import Testing
    import UIKit

    @testable import FutoNotesNative

    @Suite @MainActor
    struct TextFirstCaretOwnershipTests {
        private func markWord(_ harness: TextFirstHarness, text: String = "word") {
            let word = (harness.tv.text as NSString).range(of: text)
            harness.controller.applying += 1
            harness.tv.selectedRange = word
            harness.controller.applying -= 1
            _ = harness.controller.textView(
                harness.tv, shouldChangeTextIn: word, replacementText: text)
            harness.tv.setMarkedText(text, selectedRange: NSRange(location: 2, length: 0))
        }

        @Test func quickAttachAdoptsTheInitialBodySelection() throws {
            let source = "---\ntitle: visible\n---\n" + TextFirstOpeningTests.note()
            let opening = try TextFirstOpeningTests.Opening(source)
            #expect(opening.controller.openingOps.isEmpty)
            try opening.land()
            let current = try opening.controller.session.currentSelection()
            let expected = try opening.controller.engineRange(current.selection)
            #expect(expected.location > 0)
            #expect(opening.tv.selectedRange == expected)
            #expect(opening.controller.engineSelection == expected)
            opening.controller.checkDivergence()
            opening.type("X")
            let edited = try opening.controller.session.sourceText()
            #expect(edited.hasPrefix("---\ntitle: visible\n---\n"))
            #expect(edited.contains("X"))
        }

        @Test(arguments: ["word", "e\u{301}rd"])
        func anExplicitCommitSuppliesItsText(committed: String) throws {
            let marked = committed == "word" ? "word" : "érd"
            let harness = TextFirstHarness("😀 \(marked)")
            harness.select(5, 5)
            markWord(harness, text: marked)
            let range = NSRange(location: 3, length: marked.utf16.count)
            _ = harness.controller.textView(
                harness.tv, shouldChangeTextIn: range, replacementText: committed)
            harness.tv.insertText(committed)
            #expect(!harness.controller.engineComposing)
            #expect(harness.tv.selectedRange.location == 3 + committed.utf16.count)
            #expect(harness.source.isSameUtf16(as: "😀 \(committed)"))
            harness.type("X")
            #expect(harness.source.isSameUtf16(as: "😀 \(committed)X"))
        }

        @Test(arguments: ["word", "e\u{301}rd"])
        func anExplicitCellCommitSuppliesItsText(committed: String) throws {
            let marked = committed == "word" ? "word" : "érd"
            let harness = TextFirstHarness("| a | b |\n|---|---|\n| \(marked) | y |\n")
            let word = (harness.tv.text as NSString).range(of: marked)
            let hit = try #require(harness.controller.tableCellHit(atStart: word.location))
            harness.controller.openCellEditor(hit)
            let editor = try #require(harness.controller.cellEditor)
            editor.field.selectedRange = NSRange(location: 2, length: 0)
            editor.applying += 1
            editor.field.selectedRange = NSRange(location: 0, length: marked.utf16.count)
            editor.applying -= 1
            _ = editor.textView(
                editor.field, shouldChangeTextIn: editor.field.selectedRange,
                replacementText: marked)
            editor.field.setMarkedText(marked, selectedRange: NSRange(location: 2, length: 0))
            _ = editor.textView(
                editor.field,
                shouldChangeTextIn: NSRange(location: 0, length: marked.utf16.count),
                replacementText: committed)
            editor.field.insertText(committed)
            #expect(!harness.controller.engineComposing)
            #expect(editor.field.selectedRange.location == committed.utf16.count)
            editor.field.insertText("X")
            #expect(
                harness.source.isSameUtf16(
                    as: "| a | b |\n|---|---|\n| \(committed)X | y |"))
        }

        @Test(arguments: [false, true])
        func selectionAdoptionUpdatesTheDisplayBeforeDecoding(drainFirst: Bool) throws {
            let harness = TextFirstHarness("[[old]] tail", id: "old")
            harness.select(harness.controller.mirrorLength, harness.controller.mirrorLength)
            _ = try harness.store.rename(oldId: "old", newId: "long name")
            #expect(try harness.controller.session.revision() != harness.controller.rev)
            harness.controller.checkDivergence()
            if drainFirst { _ = try harness.controller.session.takeCoordinatedChanges() }
            try harness.controller.adoptEngineSelection(operation: "revision skew regression")
            #expect(harness.tv.text.isSameUtf16(as: try harness.controller.session.displayText()))
            #expect(harness.controller.rev == (try harness.controller.session.revision()))
            #expect(harness.tv.selectedRange.location == harness.controller.mirrorLength)
            #expect(harness.controller.recoveries.isEmpty)
        }

        @Test(arguments: [false, true])
        func aMarkedSelectionMapsWhenItEnds(fromView: Bool) throws {
            let harness = TextFirstHarness("x tail")
            harness.select(0, 1)
            _ = harness.controller.textView(
                harness.tv, shouldChangeTextIn: harness.tv.selectedRange, replacementText: "**abc**"
            )
            harness.tv.setMarkedText("**abc**", selectedRange: NSRange(location: 7, length: 0))
            harness.tv.fingerIsDown = fromView
            harness.tv.selectedRange = NSRange(location: 3, length: 0)
            #expect(harness.controller.engineComposing)
            #expect(try harness.controller.session.sourceText() == "x tail")
            harness.tv.unmarkText()
            #expect(harness.tv.selectedRange == NSRange(location: 1, length: 0))
            harness.type("X")
            #expect(harness.display == "aXbc tail")
        }

        @Test func aCellMarkedSelectionMapsWhenItEnds() throws {
            let harness = TextFirstHarness("| a | b |\n|---|---|\n| word | y |\n")
            let word = (harness.tv.text as NSString).range(of: "word")
            let hit = try #require(harness.controller.tableCellHit(atStart: word.location))
            harness.controller.openCellEditor(hit)
            let editor = try #require(harness.controller.cellEditor)
            editor.field.selectedRange = NSRange(location: 0, length: 4)
            _ = editor.textView(
                editor.field, shouldChangeTextIn: editor.field.selectedRange,
                replacementText: "**abc**")
            editor.field.setMarkedText("**abc**", selectedRange: NSRange(location: 7, length: 0))
            editor.field.selectedRange = NSRange(location: 3, length: 0)
            #expect(harness.controller.engineComposing)
            harness.controller.finishComposition()
            #expect(editor.field.markedTextRange == nil)
            #expect(editor.field.selectedRange == NSRange(location: 1, length: 0))
            editor.field.insertText("X")
            #expect(harness.display.contains("aXbc"))
        }

        @Test func aMarkedTextUpdateReportsItsChangedSelection() throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            markWord(harness)
            harness.tv.setMarkedText("word", selectedRange: NSRange(location: 1, length: 0))
            #expect(harness.controller.engineComposing)
            harness.tv.unmarkText()
            #expect(harness.tv.selectedRange == NSRange(location: 4, length: 0))
            harness.type("X")
            #expect(harness.source == "😀 wXord")
        }

        @Test(arguments: ["word", "words"])
        func aMarkedTextUpdateReportsTheSameInteriorCaret(updated: String) throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            markWord(harness)
            let selected = harness.tv.selectedRange
            harness.tv.setMarkedText(updated, selectedRange: NSRange(location: 2, length: 0))
            #expect(harness.tv.selectedRange == selected)
            #expect(harness.controller.engineComposing)
            harness.tv.unmarkText()
            #expect(harness.tv.selectedRange == NSRange(location: 5, length: 0))
            harness.type("X")
            #expect(harness.source == "😀 woX" + String(updated.dropFirst(2)))
            #expect(harness.controller.divergences.isEmpty)
        }

        @Test(arguments: ["word", "words"])
        func aCellMarkedTextUpdateReportsTheSameInteriorCaret(updated: String) throws {
            let harness = TextFirstHarness("| a | b |\n|---|---|\n| word | y |\n")
            let word = (harness.tv.text as NSString).range(of: "word")
            let hit = try #require(harness.controller.tableCellHit(atStart: word.location))
            harness.controller.openCellEditor(hit)
            let editor = try #require(harness.controller.cellEditor)
            editor.field.selectedRange = NSRange(location: 0, length: 4)
            _ = editor.textView(
                editor.field, shouldChangeTextIn: editor.field.selectedRange,
                replacementText: "word")
            editor.field.setMarkedText("word", selectedRange: NSRange(location: 2, length: 0))
            let selected = editor.field.selectedRange
            editor.field.setMarkedText(updated, selectedRange: NSRange(location: 2, length: 0))
            #expect(editor.field.selectedRange == selected)
            #expect(harness.controller.engineComposing)
            editor.finishComposition()
            #expect(editor.field.selectedRange == NSRange(location: 2, length: 0))
            editor.field.insertText("X")
            #expect(harness.source.contains("| woX" + String(updated.dropFirst(2)) + " | y |"))
            #expect(harness.controller.divergences.isEmpty)
        }

        @Test func anUneditedMarkedWordKeepsItsMidWordCaret() throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            let revision = harness.controller.rev
            markWord(harness)
            #expect(harness.controller.engineComposing)
            harness.tv.unmarkText()
            #expect(harness.controller.rev == revision)
            #expect(harness.tv.selectedRange == NSRange(location: 5, length: 0))
            #expect(harness.controller.engineSelection == harness.tv.selectedRange)
            harness.type("X")
            #expect(harness.source == "😀 woXrd")
            #expect(harness.controller.divergences.isEmpty)
        }

        @Test func aRepeatedMarkedWordReportsItsUnchangedInteriorCaret() throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            let revision = harness.controller.rev
            markWord(harness)
            harness.tv.setMarkedText("word", selectedRange: NSRange(location: 2, length: 0))
            harness.tv.unmarkText()
            #expect(harness.controller.rev == revision)
            #expect(harness.tv.selectedRange == NSRange(location: 5, length: 0))
            #expect(harness.controller.engineSelection == harness.tv.selectedRange)
            harness.type("X")
            #expect(harness.source == "😀 woXrd")
            #expect(harness.controller.divergences.isEmpty)
        }

        @Test func aNilParagraphKeyAdoptsTheRequestedSelection() throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            let revision = harness.controller.rev
            #expect(
                !harness.controller.paragraphKey(
                    .backspace, range: NSRange(location: 0, length: 0), onlyIfChanged: true))
            #expect(harness.controller.rev == revision)
            #expect(harness.tv.selectedRange == NSRange(location: 0, length: 0))
            #expect(harness.controller.engineSelection == harness.tv.selectedRange)
            harness.type("X")
            #expect(harness.source == "X😀 word")
        }

        @Test(arguments: [false, true])
        func aCellUnmarkWithoutDelegateKeepsTheWord(edited: Bool) throws {
            try checkCellUnmark(edited: edited, sendsChange: false)
        }

        @Test(arguments: [false, true])
        func aNilCellCommitAdoptsTheEngineCaret(edited: Bool) throws {
            try checkCellUnmark(edited: edited, sendsChange: true)
        }

        private func checkCellUnmark(edited: Bool, sendsChange: Bool) throws {
            let harness = TextFirstHarness("| a | b |\n|---|---|\n| word | y |\n")
            let word = (harness.tv.text as NSString).range(of: "word")
            let hit = try #require(harness.controller.tableCellHit(atStart: word.location))
            harness.controller.openCellEditor(hit)
            let editor = try #require(harness.controller.cellEditor)
            editor.field.selectedRange = NSRange(location: 2, length: 0)
            let revision = harness.controller.rev
            editor.applying += 1
            editor.field.selectedRange = NSRange(location: 0, length: 4)
            editor.applying -= 1
            _ = editor.textView(
                editor.field, shouldChangeTextIn: NSRange(location: 0, length: 4),
                replacementText: "word")
            editor.field.setMarkedText("word", selectedRange: NSRange(location: 2, length: 0))
            #expect(harness.controller.engineComposing)
            if edited {
                editor.field.setMarkedText("word", selectedRange: NSRange(location: 2, length: 0))
            }
            if !sendsChange { editor.field.delegate = nil }
            editor.field.unmarkText()
            if !sendsChange { editor.field.delegate = editor }
            #expect(!harness.controller.engineComposing)
            #expect(harness.controller.rev == revision)
            let caret = 2
            #expect(editor.field.selectedRange == NSRange(location: caret, length: 0))
            #expect(
                harness.controller.engineSelection
                    == NSRange(location: word.location + caret, length: 0))
            editor.field.insertText("X")
            #expect(harness.source.contains("| woXrd | y |"))
            #expect(harness.controller.divergences.isEmpty)
        }

        @Test func recoveryAdoptsAnUnchangedRevisionSelection() throws {
            let harness = TextFirstHarness("😀 word")
            harness.select(5, 5)
            _ = try harness.controller.session.selectUtf16(
                expected: harness.controller.rev, range: EditorUtf16Range(start: 3, end: 3))
            harness.controller.recover(
                TextFirstEditorController.ReconcileMismatch(), context: "selection regression")
            #expect(harness.tv.selectedRange == NSRange(location: 3, length: 0))
            #expect(harness.controller.engineSelection == harness.tv.selectedRange)
        }
    }
#endif
