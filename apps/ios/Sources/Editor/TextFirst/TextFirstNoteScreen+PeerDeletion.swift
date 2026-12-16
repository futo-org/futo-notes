import SwiftUI
import UIKit

extension TextFirstNoteScreen {
    /// A clean checkpoint leaves a missing note editable. Retire that attachment before
    /// another input can recreate it, but never dismiss a picker or a note pushed above it.
    /// Keep the notification while covered/opening and recheck intent when it becomes visible.
    func closePeerDeletedNote(appearing: Bool = false) {
        guard let target = peerDeletedTarget, let controller, !leaving else { return }
        if store.notes.contains(where: { $0.id == target }) {
            peerDeletedTarget = nil
            return
        }
        if controller.dirty || controller.engineComposing
            || titleField != splitId(id: noteId).title
        {
            peerDeletedTarget = nil
            return
        }
        // A photo still saving is an unsaved contribution: keep the editor and the deletion. When
        // the last one settles the controller asks again, on the main actor with nothing between:
        // a landed photo or an edit made meanwhile is dirty, or its save recreated the note (it
        // exists again), and the edit wins above; with neither, the clean note closes here.
        if controller.pendingImageInserts > 0 {
            controller.onImageInsertsSettled = { closePeerDeletedNote() }
            return
        }
        guard !controller.engineBusy, !actionBusy,
            !showMove, !showRename, !showDeleteConfirm,
            navPath.count == depth,
            navPath.last == .note(originalId) || navPath.last == .newNote(originalId)
        else { return }
        // The iPad's table picker popover leaves the note in view: close it with the note
        // (nothing reopens this check when the popover goes).
        if !appearing, controller.tablePopover == nil {
            guard let visible = controller.textView.window?.rootViewController?.topmost.view,
                controller.textView.isDescendant(of: visible)
            else { return }
        }
        controller.closeTablePopover()
        peerDeletedTarget = nil
        // Discard fences already queued saves synchronously; there is no await between the
        // clean check and retiring input. Dirty drafts use the ordinary edit-wins checkpoint.
        discardDraft()
        store.showTransient(LocalizedMessage("notes.deletedElsewhere"))
    }
}
