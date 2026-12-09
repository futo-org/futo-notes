#if DEBUG
    import Foundation
    import SwiftUI
    import Testing
    import UIKit
    import UniformTypeIdentifiers

    @testable import FutoNotesNative

    /// Exercise the shipping screen's summary subscriber, not just the Store's no-op clean save.
    @Suite(.serialized) @MainActor
    struct TextFirstPeerDeletionTests {
        @MainActor
        private final class Screen {
            let fixture = TextFirstHarness("DELETE_PRISTINE")
            var path: [Route] = [.note("note")]
            var store: NotesStore!
            var window: UIWindow!
            var host: UIViewController!
            var controller: TextFirstEditorController!

            func open() async throws {
                _ = await fixture.controller.close()
                store = NotesStore(
                    notesRoot: fixture.root,
                    searchIndex: fixture.root.appendingPathComponent("index"))
                #expect(await fixture.until { self.store.hasBootstrapped })
                host = UIHostingController(
                    rootView: TextFirstNoteScreen(
                        noteId: "note", autoFocus: false,
                        navPath: Binding(get: { self.path }, set: { self.path = $0 })
                    ).environmentObject(store))
                let scene = try #require(
                    UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
                window = UIWindow(windowScene: scene)
                window.frame = CGRect(x: 0, y: 0, width: 390, height: 700)
                window.rootViewController = host
                window.makeKeyAndVisible()
                host.view.layoutIfNeeded()
                #expect(await fixture.until { self.editor(in: self.host.view)?.controller != nil })
                controller = try #require(editor(in: host.view)?.controller)
                #expect(!controller.dirty)
            }

            func title(in view: UIView) -> UITextView? {
                if let field = view as? TitleTextView { return field }
                return view.subviews.lazy.compactMap { self.title(in: $0) }.first
            }

            private func editor(in view: UIView) -> TextFirstTextView? {
                if let text = view as? TextFirstTextView { return text }
                return view.subviews.lazy.compactMap { self.editor(in: $0) }.first
            }

            func publish(deleted: [String], renamed: [RenamePair] = []) async {
                store.localTreeChanged(
                    SyncSummary(
                        uploaded: 0, downloaded: 0, deleted: UInt32(deleted.count), conflicts: 0,
                        localWritesApplied: 1, failures: [], failureMessage: nil,
                        updatedIds: [], deletedIds: deleted, peerUpdatedIds: [],
                        peerDeletedIds: deleted, renamed: renamed, writeRefusal: nil))
                #expect(await fixture.until { self.store.localTreeChange?.deletedIds == deleted })
            }

            func peerDelete() async throws {
                // Sync applies the remote tombstone directly, then projects its summary through
                // NotesStore. A local store.delete would instead terminate the attachment itself.
                try FileManager.default.removeItem(
                    at: fixture.root.appendingPathComponent("note.md"))
                await publish(deleted: ["note"])
            }

            func tearDown() {
                controller?.discard()
                window?.isHidden = true
                window?.rootViewController = nil
                host = nil
            }
        }

        @Test func aPeerDeletionClosesTheCleanVisibleEditorBeforeItCanRecreateTheNote() async throws
        {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try await screen.peerDelete()
            #expect(await screen.fixture.until { screen.path.isEmpty })
            #expect(screen.controller.isClosed)
            #expect(screen.store.transientMessage?.path == "notes.deletedElsewhere")
            #expect(
                !FileManager.default.fileExists(
                    atPath: screen.fixture.root.appendingPathComponent("note.md").path))
        }

        @Test func aPeerDeletionKeepsAndSavesAnUnsavedContribution() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            let text = screen.controller.textView
            text.selectedRange = NSRange(location: text.text.utf16.count, length: 0)
            text.insertText(" LOCAL")
            #expect(screen.controller.dirty)
            // Hold the debounce so the peer deletion definitely precedes the local save.
            screen.controller.saveTimer?.invalidate()
            screen.controller.saveTimer = nil
            try await screen.peerDelete()
            #expect(await screen.fixture.until { !screen.controller.dirty })
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            #expect(
                try String(
                    contentsOf: screen.fixture.root.appendingPathComponent("note.md"),
                    encoding: .utf8) == "DELETE_PRISTINE LOCAL")
        }

        // A photo still saving leaves the editor clean; closing then would refuse the insertion
        // and delete the saved file. VaultImages.save cannot be held open, so a photo whose bytes
        // are still on their way stands counted in `pendingImageInserts` until the test settles
        // it: each step below is established before the next, with no race against the save.
        private func photoStillSaving(_ screen: Screen) async throws {
            screen.controller.pendingImageInserts += 1
            try await screen.peerDelete()
            // The deletion reached the screen and waits for the photo.
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
        }

        private func savedImageName(_ screen: Screen) throws -> String {
            let source = try screen.controller.session.sourceText()
            return try #require(
                source.range(of: #"image-[^)]*\.png"#, options: .regularExpression)
                    .map { String(source[$0]) })
        }

        @Test func aPeerDeletionWaitsForASavingPhotoAndKeepsTheNoteWhenItLands() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try await photoStillSaving(screen)
            let claim = try #require(screen.controller.beginImageInsertion())
            #expect(
                await screen.controller.insertImage(
                    data: TextFirstHarness.png(8, 8), ext: "png", claim: claim))
            screen.controller.imageInsertSettled()
            let name = try savedImageName(screen)
            let file = screen.controller.imageRoot.appendingPathComponent(name)
            defer { try? FileManager.default.removeItem(at: file) }
            // Past the decision and the save that recreates the note: still open.
            #expect(await screen.fixture.until { !screen.controller.dirty })
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            #expect(screen.store.transientMessage == nil)
            #expect(FileManager.default.fileExists(atPath: file.path))
            #expect(
                try String(
                    contentsOf: screen.fixture.root.appendingPathComponent("note.md"),
                    encoding: .utf8
                ).contains(name))
        }

        @Test func aPeerDeletionClosesTheNoteOnlyAfterTheWaitingPhotoFailed() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try await photoStillSaving(screen)
            // A claim from another session is stale: the save succeeds, the insert is refused.
            let other = TextFirstHarness("other\n", id: "other")
            let foreign = try #require(other.controller.beginImageInsertion())
            #expect(
                !(await screen.controller.insertImage(
                    data: TextFirstHarness.png(8, 8), ext: "png", claim: foreign)))
            // Failed, but the waiting photo has not settled: the note stays.
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            screen.controller.imageInsertSettled()
            #expect(await screen.fixture.until { screen.path.isEmpty })
            #expect(screen.controller.isClosed)
            #expect(screen.store.transientMessage?.path == "notes.deletedElsewhere")
        }

        @Test func aPhotoPastedWhileTheDeletionWaitsIsCountedBeforeItsSaveStarts() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try await photoStillSaving(screen)
            UIPasteboard.general.setData(
                TextFirstHarness.png(8, 8), forPasteboardType: UTType.png.identifier)
            defer { UIPasteboard.general.items = [] }
            // No await between: the pasted photo's Task has not run when the first one fails.
            #expect(screen.controller.pasteImageFromPasteboard())
            screen.controller.imageInsertSettled()
            #expect(!screen.controller.isClosed)
            #expect(await screen.fixture.until { screen.controller.pendingImageInserts == 0 })
            let name = try savedImageName(screen)
            let file = screen.controller.imageRoot.appendingPathComponent(name)
            defer { try? FileManager.default.removeItem(at: file) }
            #expect(FileManager.default.fileExists(atPath: file.path))
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            #expect(screen.store.transientMessage == nil)
        }

        @Test func anEditSavedWhileTheDeletionWaitsKeepsTheNoteThoughThePhotoFails() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try await photoStillSaving(screen)
            let text = screen.controller.textView
            text.selectedRange = NSRange(location: text.text.utf16.count, length: 0)
            text.insertText(" LOCAL")
            // The save recreates the note (edit wins) and leaves the editor clean.
            await withCheckedContinuation { done in
                screen.controller.checkpoint { done.resume() }
            }
            #expect(!screen.controller.dirty)
            screen.controller.imageInsertSettled()
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            #expect(screen.store.transientMessage == nil)
            #expect(
                try String(
                    contentsOf: screen.fixture.root.appendingPathComponent("note.md"),
                    encoding: .utf8) == "DELETE_PRISTINE LOCAL")
        }

        @Test func aCoveredEditorDoesNotPopTheScreenAboveIt() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            screen.path.append(.note("other"))
            try await screen.peerDelete()
            #expect(screen.path == [.note("note"), .note("other")])
            #expect(!screen.controller.isClosed)
            #expect(screen.store.transientMessage == nil)
        }

        @Test func aFullScreenPickerIsNotDismissedByAPeerDeletion() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            let picker = UIViewController()
            picker.modalPresentationStyle = .fullScreen
            await withCheckedContinuation { done in
                screen.host.present(picker, animated: false) { done.resume() }
            }
            try await screen.peerDelete()
            #expect(screen.path == [.note("note")])
            #expect(screen.host.presentedViewController === picker)
            #expect(!screen.controller.isClosed)
            await withCheckedContinuation { done in
                picker.dismiss(animated: false) { done.resume() }
            }
            #expect(await screen.fixture.until { screen.path.isEmpty })
            #expect(screen.controller.isClosed)
        }

        @Test func aReportedRenameFollowsItsTargetUnlessThatTargetWasAlsoDeleted() async throws {
            for deleteTarget in [false, true] {
                let screen = Screen()
                try await screen.open()
                defer { screen.tearDown() }
                let target = screen.fixture.root.appendingPathComponent("renamed.md")
                try FileManager.default.moveItem(
                    at: screen.fixture.root.appendingPathComponent("note.md"), to: target)
                if deleteTarget { try FileManager.default.removeItem(at: target) }
                await screen.publish(
                    deleted: deleteTarget ? ["renamed"] : ["note"],
                    renamed: [RenamePair(fromId: "note", toId: "renamed")])
                if deleteTarget {
                    #expect(await screen.fixture.until { screen.path.isEmpty })
                    #expect(screen.controller.isClosed)
                } else {
                    #expect(await screen.fixture.until { screen.controller.noteId == "renamed" })
                    #expect(screen.path == [.note("note")])
                    #expect(!screen.controller.isClosed)
                    #expect(try String(contentsOf: target, encoding: .utf8) == "DELETE_PRISTINE")
                }
            }
        }

        @Test func aPendingTitleIsNotDiscardedAsACleanBody() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            let title = try #require(screen.title(in: screen.host.view))
            #expect(title.becomeFirstResponder())
            // Replace the whole title the way a keystroke does: ask the delegate, then insert.
            title.selectedTextRange = title.textRange(
                from: title.beginningOfDocument, to: title.endOfDocument)
            let replaced = NSRange(location: 0, length: (title.text ?? "").utf16.count)
            if title.delegate?.textView?(
                title, shouldChangeTextIn: replaced, replacementText: "unfinished title") ?? true
            {
                title.insertText("unfinished title")
            }
            #expect(!screen.controller.dirty)
            try await screen.peerDelete()
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
            #expect(title.text == "unfinished title")
        }

        @Test func aRecreatedFileIsNotClosedByAnOlderDeletionSummary() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            try "RECREATED".write(
                to: screen.fixture.root.appendingPathComponent("note.md"),
                atomically: true, encoding: .utf8)
            await screen.publish(deleted: ["note"])
            #expect(await screen.fixture.until { screen.controller.textView.text == "RECREATED" })
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
        }

        @Test func aLaterRenameInvalidatesACoveredDeletionBeforeThePickerReturns() async throws {
            let screen = Screen()
            try await screen.open()
            defer { screen.tearDown() }
            let picker = UIViewController()
            picker.modalPresentationStyle = .fullScreen
            await withCheckedContinuation { done in
                screen.host.present(picker, animated: false) { done.resume() }
            }
            try await screen.peerDelete()
            try "DELETE_PRISTINE".write(
                to: screen.fixture.root.appendingPathComponent("renamed.md"),
                atomically: true, encoding: .utf8)
            await screen.publish(
                deleted: [], renamed: [RenamePair(fromId: "note", toId: "renamed")])
            #expect(await screen.fixture.until { screen.controller.noteId == "renamed" })
            await withCheckedContinuation { done in
                picker.dismiss(animated: false) { done.resume() }
            }
            #expect(screen.path == [.note("note")])
            #expect(!screen.controller.isClosed)
        }
    }
#endif
