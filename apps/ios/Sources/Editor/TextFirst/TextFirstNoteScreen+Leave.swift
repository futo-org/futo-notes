import SwiftUI

extension TextFirstNoteScreen {
    func leave() {
        guard !leaving else { return }
        leaving = true
        openTicket += 1
        renameTask?.cancel()
        #if FUTO_DEBUG_BUILD
            if PuppetVerbs.shared.openNote == noteId { PuppetVerbs.shared.openNote = nil }
        #endif
        guard let controller else {
            store.releaseDraftOwnership(token: ownerToken)
            return
        }
        self.controller = nil
        // The iPad's table picker is presented from the window, not this screen: it goes too.
        controller.closeTablePopover()
        #if DEBUG
            PuppetNativeEditor.shared.clear(controller)
        #endif
        // A fold hands the note to the other shell's screen, which reopens it as new.
        let untouched =
            autoFocus && !shellHandoff.active && titleField == splitId(id: originalId).title
            && !controller.dirty
        let token = ownerToken
        // A title typed within the rename's debounce commits with the leave.
        let pending = titleField != splitId(id: controller.noteId).title ? titleField : nil
        let action = actionTask
        let rename = renameTask
        let pendingWork = Task<Void, Never> {
            await action?.value
            await rename?.value
        }
        TextFirstLeaves.leave(
            controller: controller, store: store, ownerToken: token,
            discardIfEmpty: untouched, originalId: originalId, pendingTitle: pending,
            renaming: pendingWork)
    }

    /// The user confirmed losing the unsaved edits: end the attachment and go back.
    func discardDraft() {
        guard let controller else { return }
        leaving = true
        openTicket += 1
        renameTask?.cancel()
        self.controller = nil
        #if DEBUG
            PuppetNativeEditor.shared.clear(controller)
        #endif
        controller.discard()
        store.releaseDraftOwnership(token: ownerToken)
        if !navPath.isEmpty { navPath.removeLast() }
    }
}
