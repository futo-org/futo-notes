import SwiftUI

/// Shown over the app while its notes folder is gone (deleted in the Files
/// app). Try again rereads it once restored; the app's own folder can also be
/// made again, empty. The open editor underneath keeps its unsaved edit.
struct MissingNotesFolderView: View {
    @EnvironmentObject private var store: NotesStore
    @Environment(\.localization) private var localization

    var body: some View {
        VStack(spacing: 16) {
            Spacer()
            Image(systemName: "folder.badge.questionmark")
                .font(.system(size: 48))
                .foregroundStyle(.secondary)
            Text(localization.localizedText("storage.missingFolder.heading"))
                .font(.title2.weight(.semibold))
                .multilineTextAlignment(.center)
            Text(
                localization.localizedText(
                    "storage.missingFolder.ios.body",
                    arguments: ["folderName": store.notesRoot.lastPathComponent]
                )
            )
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            Spacer()
            Button {
                Task { await store.refreshAfterForeground() }
            } label: {
                Text(localization.localizedText("storage.missingFolder.tryAgain"))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            Button {
                Task { await store.startWithEmptyNotesFolder() }
            } label: {
                Text(localization.localizedText("storage.missingFolder.ios.startEmpty"))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
        }
        .controlSize(.large)
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.background.ignoresSafeArea())
        .ignoresSafeArea(.keyboard)
        // The editor underneath keeps focus otherwise: its keyboard and toolbar
        // stay up over this screen, and keys still reach the note.
        .onAppear {
            UIApplication.shared.sendAction(
                #selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
        .puppetVerbs(modal: true) {
            [
                PuppetVerbs.Verb("TryFolderAgain", controls: ["storage.missingFolder.tryAgain"]) {
                    await store.refreshAfterForeground()
                },
                PuppetVerbs.Verb(
                    "StartWithEmptyFolder", controls: ["storage.missingFolder.ios.startEmpty"]
                ) {
                    await store.startWithEmptyNotesFolder()
                },
            ]
        }
    }
}
