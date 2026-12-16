import UIKit

// The keyboard toolbar: the engine's selection state lights and dims the manifest's items
// (Rust `toolbar_highlights` names them), and a tap is a name map onto an engine command.

extension TextFirstEditorController {
    /// The text-first toolbar has no Text control: H1-H3 toggle back to a paragraph.
    static let hiddenToolbarItems: Set<String> = ["paragraph"]

    func installToolbar(localization: Localization) {
        linkLocalization = localization
        let accessory = EditorToolbarAccessory(
            state: toolbarState, localization: localization, hiding: Self.hiddenToolbarItems
        ) { [weak self] item in self?.toolbar(item) }
        textView.inputAccessoryView = accessory
        // Tracking starts when the guide is first asked for: ask now, so the Table button
        // finds a floating keyboard measured (`keyboardFloats`).
        textView.keyboardLayoutGuide.followsUndockedKeyboard = true
        toolbarInstalled = true
        syncToolbar()
    }

    /// Push the engine's state into the toolbar (only what changed, to spare redraws).
    func syncToolbar() {
        guard toolbarInstalled, !closed, !engineBusy else { return }
        if engineSelection.length >= Self.heavySelection {
            syncToolbarInBackground()
            return
        }
        guard let highlights = try? session.toolbarHighlights() else { return }
        applyToolbar(highlights)
    }

    func applyToolbar(_ highlights: EditorToolbarHighlights) {
        let active = Set(highlights.active)
        var disabled = Set(highlights.disabled)
        // block items and pictures cannot go in a table cell.
        if cellOpen { disabled.formUnion(Self.cellDisabledItems) }
        if toolbarState.activeFormats != active { toolbarState.activeFormats = active }
        if toolbarState.disabledFormats != disabled { toolbarState.disabledFormats = disabled }
        // Keep the controls in place; the engine dims them where they cannot run (and
        // enables indentation inside code as well as lists and quotes).
        if toolbarState.inContainer != true { toolbarState.inContainer = true }
        updateTypingAttributes(active)
    }

    /// The heading level the caret's line is drawn as, or nil: the styler's tag on the line's
    /// first character, or the empty last line's block (an empty line has no character to
    /// carry it). The line is `lineRange`'s own, which also ends at U+2028, U+2029 and U+0085:
    /// an empty one (the caret at the end of the text after a line ending, or in an empty
    /// note) has no character to read.
    var caretHeadingLevel: Int? {
        let text = storage.string as NSString
        let caret = textView.selectedRange.location
        guard caret <= text.length else { return nil }
        let line = text.lineRange(for: NSRange(location: caret, length: 0))
        guard line.length > 0 else {
            return (trailingBlock?.heading ?? 0) > 0 ? trailingBlock?.heading : nil
        }
        return storage.attribute(.tfHeading, at: line.location, effectiveRange: nil) as? Int
    }

    /// A collapsed toggle changes what the next character will be before any text exists.
    private func updateTypingAttributes(_ active: Set<String>) {
        guard textView.selectedRange.length == 0 else { return }
        var attributes = textView.typingAttributes
        // After an image or a list marker the view offers its hidden glyphs' attributes; text
        // typed there is plain.
        attributes = Self.withoutAtomLook(attributes)
        let base = (attributes[.font] as? UIFont) ?? Self.bodyFont
        // A heading is drawn bold at every level, so its next character stays bold.
        attributes[.font] = Typography.toggled(
            base, bold: active.contains("bold"), italic: active.contains("italic"),
            keepsBold: caretHeadingLevel != nil)
        // Strike is not a font trait: the next character must carry it as typed, or only the
        // first one (restyled after the engine answers) is struck.
        if active.contains("strikethrough") {
            attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        } else {
            attributes[.strikethroughStyle] = nil
        }
        textView.typingAttributes = attributes
    }

    func toolbar(_ item: ToolbarItemSpec) {
        switch item.action {
        case .dismiss: textView.resignFirstResponder()
        case .pickImage(let source): pickImage(source: source)
        case .exec: run(toolbarCommand: item.id)
        }
    }

    private func run(toolbarCommand id: String) {
        guard !closed, !engineBusy else { return }
        finishComposition()
        switch id {
        case "undo": undo()
        case "redo": redo()
        case "bold": toolbarFormat(.bold)
        case "italic": toolbarFormat(.italic)
        case "strikethrough": toolbarFormat(.strike)
        case "heading-1": block(.toggleHeading(level: 1))
        case "heading-2": block(.toggleHeading(level: 2))
        case "heading-3": block(.toggleHeading(level: 3))
        case "quote": block(.quote)
        case "code-block": block(.wrapCodeBlock)
        case "bullet-list": block(.bulletList)
        case "ordered-list": block(.orderedList)
        case "task-list": block(.taskList)
        case "indent": block(.indent)
        case "outdent": block(.outdent)
        case "table": toggleTablePicker()
        case "link": presentLinkPrompt(localization: linkLocalization ?? Localization.system())
        default: break  // camera and image (M5)
        }
    }

    func format(_ format: EditorInlineFormat) {
        runCommand("format") { session, expected in
            try session.toggleFormat(expected: expected, format: format)
        }
    }

    /// A toolbar tap: a caret inside a word or at its start formats the whole word, so a
    /// caret on a line as long as a heavy selection runs off the main thread as one does.
    func toolbarFormat(_ format: EditorInlineFormat) {
        let selection = effectiveSelection
        let heavy =
            selection.length == 0 && lineLength(at: selection.location) >= Self.heavySelection
        runCommand("format", heavy: heavy) { session, expected in
            try session.toggleToolbarFormat(expected: expected, format: format)
        }
    }

    /// The UTF-16 length of the engine line (split at LF only) holding `location`.
    private func lineLength(at location: Int) -> Int {
        let text = textView.textStorage.string as NSString
        let start = text.range(
            of: "\n", options: .backwards, range: NSRange(location: 0, length: location))
        let from = start.location == NSNotFound ? 0 : start.location + 1
        let end = text.range(
            of: "\n", range: NSRange(location: location, length: text.length - location))
        return (end.location == NSNotFound ? text.length : end.location) - from
    }

    func block(_ command: EditorBlockCommand, then: (() -> Void)? = nil) {
        let range = Self.range(effectiveSelection)
        runCommand("block command", then: then) { session, expected in
            try session.blockCommandUtf16(expected: expected, range: range, command: command)
        }
    }

    /// The iPad's table picker popover while this editor's is on screen.
    var tablePopover: TableSizePopoverController? {
        let top = textView.window?.rootViewController?.topmost as? TableSizePopoverController
        return top?.owner === self ? top : nil
    }

    /// The open table size picker: the keyboard's stand-in on iPhone, a popover on iPad.
    var tablePicker: TableSizePickerView? {
        (textView.inputView as? TableSizePickerView) ?? tablePopover?.picker
    }

    /// Close the iPad picker as cancelled, from the editor's side (Table again, the keyboard
    /// going away, the note deleted elsewhere).
    func closeTablePopover() {
        guard let popover = tablePopover, !popover.isBeingDismissed else { return }
        popover.closedByEditor = true
        popover.picker.leave()
        popover.dismiss(animated: true)
    }

    /// The Table button swaps the keyboard for a size picker (a popover on iPad); tapping it
    /// again, Cancel, or the keyboard going away puts the keyboard back without a table, as
    /// does a tap outside the popover.
    func toggleTablePicker() {
        if tablePopover != nil {
            closeTablePopover()
            return
        }
        if textView.inputView is TableSizePickerView {
            textView.inputView = nil
            textView.reloadInputViews()
            return
        }
        let picker = TableSizePickerView(localization: linkLocalization ?? Localization.system())
        if textView.traitCollection.userInterfaceIdiom == .pad {
            presentTablePopover(picker)
            return
        }
        picker.onFinish = { [weak self] size, fromWindow in
            guard let self else { return }
            self.textView.inputView = nil
            if !fromWindow { self.textView.reloadInputViews() }
            self.insertTable(size)
        }
        textView.inputView = picker
        textView.reloadInputViews()
    }

    /// iPad: never swap the keyboard (crash #1884 threw inside UIKit's swap). The picker opens
    /// in a popover pointing at the Table button with the keyboard left as it is; a floating
    /// keyboard would cover it (the keyboard draws above the app), so then the keyboard is put
    /// away and the picker shows in the middle of the window, and a cancel brings it back.
    private func presentTablePopover(_ picker: TableSizePickerView) {
        guard let presenter = textView.window?.rootViewController?.topmost,
            let host = presenter.viewIfLoaded
        else { return }
        let floating = keyboardFloats
        var rect = CGRect(x: host.bounds.midX, y: host.bounds.maxY, width: 0, height: 0)
        if floating {
            rect.origin.y = host.bounds.midY
        } else if let toolbar = textView.inputAccessoryView, let screen = toolbar.window?.screen {
            let button =
                toolbarState.tableButtonFrame
                ?? CGRect(x: toolbar.bounds.midX, y: 0, width: 0, height: toolbar.bounds.height)
            // The toolbar is in the keyboard's window, not the app's: through the screen.
            rect = host.convert(
                toolbar.convert(button, to: screen.coordinateSpace), from: screen.coordinateSpace)
        }
        let popover = TableSizePopoverController(
            picker: picker, owner: self, from: host, rect: rect, keyboardPutAway: floating)
        picker.onFinish = { [weak self, weak popover] size, fromWindow in
            guard let self else { return }
            if !fromWindow, let popover, popover.presentingViewController != nil {
                popover.dismiss(animated: true)
            }
            let refocus = popover.map { $0.keyboardPutAway && !$0.closedByEditor } ?? false
            if size == nil, refocus, !self.closed { self.textView.becomeFirstResponder() }
            self.insertTable(size, refocus: refocus)
        }
        if floating { textView.resignFirstResponder() }
        presenter.present(popover, animated: true)
    }

    /// The keyboard floats (iPad): the keyboard layout guide, following an undocked keyboard,
    /// is narrower than the window (measured on iPadOS 27.2: 334 of 1032 points floating, the
    /// full width docked, in portrait and landscape). An unmeasured guide is empty: docked.
    private var keyboardFloats: Bool {
        guard let window = textView.window else { return false }
        let frame = textView.convert(textView.keyboardLayoutGuide.layoutFrame, to: window)
        return frame.width > 0 && frame.height > 0 && frame.width < window.bounds.width - 1
    }

    /// Add: the engine leaves the caret in the header's first cell; open its field there, as a
    /// tap on that cell would.
    /// `refocus`: the keyboard was put away for the picker, so an Add the engine refuses (or
    /// cannot run) gives it back to the note rather than leaving nothing focused.
    private func insertTable(_ size: TableSizePickerView.Size?, refocus: Bool = false) {
        guard let size else { return }
        guard !closed, !engineBusy else {
            if refocus, !closed { textView.becomeFirstResponder() }
            return
        }
        block(.table(rows: UInt16(size.rows), columns: UInt16(size.columns))) { [weak self] in
            guard let self, !self.closed else { return }
            self.openCellEditorAtSelection()
            self.cellEditor?.scrollCellIntoView()
            if refocus, self.cellEditor == nil { self.textView.becomeFirstResponder() }
        }
    }
}
