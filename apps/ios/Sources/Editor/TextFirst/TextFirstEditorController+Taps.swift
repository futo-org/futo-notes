import UIKit

// A tap on a task's checkbox toggles it through the engine (`ToggleTask`) and leaves the caret
// and the keyboard where they were; the checkbox is drawn over the item's marker unit.

extension TextFirstEditorController: UIGestureRecognizerDelegate {
    /// Whether the selection covers all of `run`, a glyph run in `fragment`'s paragraph.
    func selectionCovers(
        _ run: NSRange, in fragment: NSTextLayoutFragment, _ manager: NSTextLayoutManager
    ) -> Bool {
        let selected = textView.selectedRange
        guard selected.length > 0 else { return false }
        let start = manager.offset(
            from: manager.documentRange.location, to: fragment.rangeInElement.location)
        return selected.location <= start + run.location
            && NSMaxRange(selected) >= start + NSMaxRange(run)
    }

    /// Repaint the rows whose image tint may change with the selection.
    func invalidateImageHighlights(old: NSRange, new: NSRange) {
        guard old.length > 0 || new.length > 0, let manager = textView.textLayoutManager,
            let content = manager.textContentManager
        else { return }
        let union = NSUnionRange(old, new)
        let from = content.location(
            manager.documentRange.location, offsetBy: min(union.location, storage.length))
        let to = content.location(
            manager.documentRange.location, offsetBy: min(NSMaxRange(union), storage.length))
        if let from, let to, let range = NSTextRange(location: from, end: to) {
            manager.invalidateRenderingAttributes(for: range)
        }
    }

    func installTapRecognizer() {
        installMarkerHold()
        layoutDelegate.host = self
        textView.textLayoutManager?.delegate = layoutDelegate
        (textView.textLayoutManager?.textContentManager as? NSTextContentStorage)?.delegate =
            typesetDelegate
        let tap = UITapGestureRecognizer(target: self, action: #selector(handleTap(_:)))
        tap.cancelsTouchesInView = false
        tap.delegate = self
        textView.addGestureRecognizer(tap)
        checkboxTap = tap
        let pan = UIPanGestureRecognizer(target: self, action: #selector(handleTablePan(_:)))
        pan.delegate = self
        textView.addGestureRecognizer(pan)
        tablePan = pan
        let tracker = TextFirstTouchTracker(target: nil, action: nil)
        tracker.onChange = { [weak self] down in
            self?.textView.fingerIsDown = down
            if !down {
                self?.renderHoldChanged()
                self?.touchEnded()
            }
        }
        textView.addGestureRecognizer(tracker)
        installBlockDrag()
    }

    /// Our recognizers share every touch, except the block lift: once it lifts, the touch is
    /// the drag's alone (the touch tracker aside, which never recognizes).
    func gestureRecognizer(
        _ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
        guard g === liftRecognizer || other === liftRecognizer else { return true }
        return g is TextFirstTouchTracker || other is TextFirstTouchTracker
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        // A table grip is its own button, not a tap on the cell under it, nor a press to lift.
        if touch.view is TextFirstTableGripControl { return false }
        // A touch in the open cell's field is the field's (it places its own caret), but a
        // sideways drag from it still scrolls the table. The block lift never takes it either.
        if let field = cellEditor?.field, touch.view?.isDescendant(of: field) == true {
            return g === tablePan
        }
        // A press that may not lift is never the lift's: the platform has it from touch-down.
        if g === liftRecognizer { return liftArmed }
        if g is TextFirstMarkerDoubleTap {
            return isMarkerDoubleTapTouch(at: touch.location(in: textView))
        }
        if g === markerHoldRecognizer {
            markerHoldArmed =
                textView.isFirstResponder
                && markerUnitFragment(at: touch.location(in: textView)) != nil
            return markerHoldArmed
        }
        touchDown(at: touch.location(in: textView))
        return true
    }

    /// What a touch coming down at `p` (text view coordinates) is on, before any recognizer acts.
    func touchDown(at p: CGPoint) {
        selectionBeforeTouch = textView.selectedRange
        touchDownTime = CACurrentMediaTime()
        touchOpensNoCaretMenu =
            markerUnitFragment(at: p) != nil || codeBlockEdge(at: p) != nil
            || tableEndsNote(below: p)
        touchHitCheckbox = checkboxFragment(at: p) != nil
        // A touch on a checkbox or a link is that control's alone: the text view does not take
        // focus (no caret, no keyboard), as Android's touch handler consumes it.
        suppressFocus =
            touchHitCheckbox || linkTarget(at: p) != nil || tableRowHit(at: p) != nil
        if suppressFocus {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                MainActor.assumeIsolated { self?.suppressFocus = false }
            }
        }
    }

    /// The touch ended or was cancelled. UIKit asks for its caret menu just after a tap; past
    /// that, a menu asked for with no new touch (a hardware key, then the menu) is UIKit's.
    func touchEnded() {
        let touch = touchDownTime
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.touchDownTime == touch else { return }
                self.touchOpensNoCaretMenu = false
            }
        }
    }

    /// UIKit's own long-press threshold: a press this long is a hold, not a tap.
    static let holdDuration: CFTimeInterval = 0.5

    var inset: UIEdgeInsets { textView.textContainerInset }

    private func fragment(at p: CGPoint) -> NSTextLayoutFragment? {
        textView.textLayoutManager?.textLayoutFragment(
            for: CGPoint(x: p.x - inset.left, y: p.y - inset.top))
    }

    /// The fragment whose list marker unit holds `p`: across the unit, from where the item's
    /// text starts to the far edge of its marker column, and the row's height with a margin.
    func markerUnitFragment(at p: CGPoint) -> TextFirstLayoutFragment? {
        guard let f = fragment(at: p) as? TextFirstLayoutFragment, let unit = f.markerUnit
        else { return nil }
        let rect = unit.rect.offsetBy(dx: inset.left, dy: f.layoutFragmentFrame.minY + inset.top)
            .insetBy(dx: 0, dy: -8)
        return rect.contains(p) ? f : nil
    }

    /// The fragment whose task checkbox (its marker unit) holds `p`.
    func checkboxFragment(at p: CGPoint) -> TextFirstLayoutFragment? {
        markerUnitFragment(at: p).flatMap { $0.block.list?.marker == .task ? $0 : nil }
    }

    /// The storage range of the image whose drawn rect holds `p`, if any.
    func imageHit(at p: CGPoint) -> NSRange? { imageAt(p)?.range }

    /// The image whose drawn rect holds `p`: its storage range and that rect in text view
    /// coordinates.
    func imageAt(_ p: CGPoint) -> (range: NSRange, frame: CGRect)? {
        guard let f = fragment(at: p) as? TextFirstLayoutFragment, !f.imageRuns.isEmpty,
            let manager = textView.textLayoutManager
        else { return nil }
        let origin = CGPoint(x: inset.left, y: inset.top + f.layoutFragmentFrame.minY)
        let local = CGPoint(x: p.x - origin.x, y: p.y - origin.y)
        let base = manager.offset(
            from: manager.documentRange.location, to: f.rangeInElement.location)
        for run in f.imageRuns {
            if let rect = f.imageRect(run), rect.contains(local) {
                return (
                    NSRange(location: base + run.range.location, length: run.range.length),
                    rect.offsetBy(dx: origin.x, dy: origin.y)
                )
            }
        }
        return nil
    }

    /// A plain tap on an image, anywhere on it, is a collapsed caret right after it (the
    /// caret is drawn at its trailing edge): typing goes after the image and Backspace removes
    /// it whole. A drag selection or select-all still selects it as one object (with the
    /// keyboard down a long-press lifts it, or its line, +BlockDrag).
    private func placeCaretAfterImage(_ range: NSRange) {
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                guard let self, !self.closed, NSMaxRange(range) <= self.storage.length else {
                    return
                }
                self.textView.selectedRange = NSRange(location: NSMaxRange(range), length: 0)
            }
        }
    }

    /// A horizontal drag that starts on a table wider than the note scrolls all its columns
    /// together, unless it starts in the system's screen-edge back swipe zone; any
    /// other drag is the text view's own, or the navigation's. The block lift begins only
    /// where it can lift (+BlockDrag).
    func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool {
        if g === liftRecognizer { return liftShouldBegin(at: g.location(in: textView)) }
        guard g === tablePan, let pan = g as? UIPanGestureRecognizer else { return true }
        let v = pan.velocity(in: textView)
        let p = pan.location(in: textView)
            .applying(
                CGAffineTransform(
                    translationX: -pan.translation(in: textView).x,
                    y: -pan.translation(in: textView).y))
        guard abs(v.x) > abs(v.y), let hit = tableRowHit(at: p),
            TextFirstTableMetrics.maxScroll(
                columns: hit.span.columns, width: images.containerWidth) > 0
        else { return false }
        return true
    }

    /// The table pan waits for the system's screen-edge back swipe to fail, so a drag
    /// that starts where that recognizer claims it (its own edge zone, not a hard-coded strip)
    /// is the back swipe, and any other drag on a wide table is the table's.
    func gestureRecognizer(
        _ g: UIGestureRecognizer, shouldRequireFailureOf other: UIGestureRecognizer
    ) -> Bool {
        guard g === tablePan, let nav = navigationController else { return false }
        return other === nav.interactivePopGestureRecognizer
    }

    /// Rules about who waits for whom.
    /// - While a press may lift, or came down on a list marker while the note is edited, UIKit's
    ///   long-presses on the note (the loupe, long-press selection) wait for ours to fail: they
    ///   act only where a press lifts or holds nothing.
    /// - The navigation's content-area back swipe waits for the table pan to fail, so a sideways
    ///   drag on a scrollable table never pops the note (at any scroll position). The
    ///   screen-edge back swipe is not held back: the table pan waits for it to fail.
    func gestureRecognizer(
        _ g: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
    ) -> Bool {
        if (g === liftRecognizer && liftArmed) || (g === markerHoldRecognizer && markerHoldArmed) {
            return other !== g && other is UILongPressGestureRecognizer && other.view === textView
        }
        if g === tablePan, #available(iOS 26.0, *), let nav = navigationController {
            return other === nav.interactiveContentPopGestureRecognizer
        }
        return false
    }

    private var navigationController: UINavigationController? {
        var responder: UIResponder? = textView
        while let r = responder {
            if let vc = r as? UIViewController, let nav = vc.navigationController { return nav }
            responder = r.next
        }
        return nil
    }

    @objc func handleTablePan(_ g: UIPanGestureRecognizer) {
        switch g.state {
        case .began:
            // The text view's own scrolling stands down for this drag.
            textView.panGestureRecognizer.isEnabled = false
            textView.panGestureRecognizer.isEnabled = true
            let start = g.location(in: textView)
                .applying(
                    CGAffineTransform(
                        translationX: -g.translation(in: textView).x,
                        y: -g.translation(in: textView).y))
            if let hit = tableRowHit(at: start) {
                tablePanRow = (hit.row, hit.span)
                tablePanOrigin = tableScroll[hit.span.tableID] ?? 0
            }
        case .changed:
            guard let (row, span) = tablePanRow else { return }
            scrollTable(
                startingAt: span.tableID, columns: span.columns,
                to: tablePanOrigin - g.translation(in: textView).x, around: row)
        default:
            tablePanRow = nil
        }
    }

    @objc func handleTap(_ g: UITapGestureRecognizer) {
        // A cell, an image or a checkbox is the engine's to change: nothing until it lands.
        if engineBusy, g.state == .ended, linkTarget(at: g.location(in: textView)) == nil {
            touchHitCheckbox = false
            suppressFocus = false
            return
        }
        // Only a tap opens a line there: a press held as long as a hold changes nothing.
        if g.state == .ended, let edge = codeBlockEdge(at: g.location(in: textView)) {
            if CACurrentMediaTime() - touchDownTime < Self.holdDuration { openLine(beside: edge) }
            return
        }
        if g.state == .ended, tableEndsNote(below: g.location(in: textView)) {
            if CACurrentMediaTime() - touchDownTime < Self.holdDuration { openLineAfterTable() }
            return
        }
        if g.state == .ended, let hit = tableCellHit(at: g.location(in: textView)) {
            suppressFocus = false
            handleCellTap(hit, at: g.location(in: textView))
            return
        }
        if g.state == .ended, openMissingCell(at: g.location(in: textView)) {
            suppressFocus = false
            return
        }
        if g.state == .ended, !touchHitCheckbox,
            let image = imageHit(at: g.location(in: textView))
        {
            placeCaretAfterImage(image)
            return
        }
        if g.state == .ended, !touchHitCheckbox,
            let target = linkTarget(at: g.location(in: textView))
        {
            suppressFocus = false
            restoreTouchSelection(selectionBeforeTouch)
            open(target)
            return
        }
        guard g.state == .ended, touchHitCheckbox,
            let f = checkboxFragment(at: g.location(in: textView)),
            let manager = textView.textLayoutManager
        else { return }
        touchHitCheckbox = false
        suppressFocus = false
        let offset = manager.offset(
            from: manager.documentRange.location, to: f.rangeInElement.location)
        // The text view may have moved its caret to the tap (and told the engine): put it back.
        toggleTask(atLineOffset: offset, keeping: selectionBeforeTouch)
    }

    /// Toggle the task on the line at `offset`, leaving the selection at `kept` (what it was
    /// before the touch, or before puppet's `ToggleTask`). In a focused note UIKit has already
    /// moved the caret to the tap and reported it, so the engine is told the kept one too.
    func toggleTask(atLineOffset offset: Int, keeping kept: NSRange) {
        toggleTask(atLineOffset: offset)
        restoreTouchSelection(kept)
    }

    private func restoreTouchSelection(_ selected: NSRange) {
        guard !closed else { return }
        guard !engineBusy, !engineComposing, textView.markedTextRange == nil else {
            applying += 1
            textView.selectedRange = selected
            applying -= 1
            return
        }
        guard selected != engineSelection else {
            do { try adoptEngineSelection(operation: "touch selection") } catch {
                recover(error, context: "touch selection")
            }
            return
        }
        reportSelection(selected)
    }

    func toggleTask(atLineOffset offset: Int) {
        guard !closed, !engineBusy else { return }
        finishComposition()
        do {
            let at = EditorUtf16Range(start: UInt64(offset), end: UInt64(offset))
            try acceptEngineResult(
                session.blockCommandUtf16(expected: rev, range: at, command: .toggleTask),
                operation: "toggle task")
        } catch { recover(error, context: "toggle task") }
    }
}

extension TextFirstEditorController {
    /// link taps in table cells (all single taps, none delayed): with no cell of this
    /// table open a tap on link text opens the link, as in a paragraph; with a cell of this table
    /// open (table editing mode) a tap on another cell opens that cell, link text or not. A tap
    /// on a link in the cell that is already open is the field's (`TextFirstCellLinkTap`).
    func handleCellTap(_ hit: TableCellHit, at p: CGPoint) {
        if !tableIsOpen(hit.span.tableID), let (_, target) = tableLinkHit(at: p) {
            restoreTouchSelection(selectionBeforeTouch)
            open(target)
            return
        }
        openCellEditor(hit, at: p)
    }

    /// A cell of the table with scroll key `key` is open.
    func tableIsOpen(_ key: Int) -> Bool {
        guard let editor = cellEditor, !editor.isFinished,
            let (span, _) = tableCell(at: editor.cellStart)
        else { return false }
        return span.tableID == key
    }
}
