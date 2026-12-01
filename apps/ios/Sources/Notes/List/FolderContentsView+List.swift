import SwiftUI

private struct FolderListItem: Identifiable {
    let path: String
    var id: String { ListRowID.folder(path) }
}

extension FolderContentsView {
    var list: some View {
        ScrollViewReader { proxy in
            rows
                .puppetVerbs {
                    navigation.sheet != nil
                        ? [] : [scrollToRowVerb(proxy, notes: { notes }, folders: { subfolders })]
                }
        }
    }

    private var rows: some View {
        List {
            if !subfolders.isEmpty, pane?.showsSubfolders ?? true {
                Section {
                    ForEach(subfolders.map { FolderListItem(path: $0) }) { item in
                        let child = item.path
                        folderLink(child) {
                            FolderRowLabel(
                                name: child.split(separator: "/").last.map(String.init) ?? child)
                        }
                        .listRowBackground(
                            folderDeleteTarget == child ? Theme.folderDeleteTint : Theme.surface
                        )
                        .accessibilityIdentifier(ListRowID.folder(child))
                        // This action only asks for confirmation. A destructive
                        // role makes List animate removal even on a button tap.
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button {
                                setFolderDeleteTarget(child)
                            } label: {
                                Label(
                                    localization.localizedText(
                                        "folders.actions.deleteFolderEllipsis"
                                    ),
                                    systemImage: "trash"
                                )
                            }
                            .tint(Theme.danger)
                        }
                        .contextMenu { folderMenu(child) }
                    }
                }
            }
            if !notes.isEmpty {
                Section {
                    // One branch around the whole ForEach, never inside a row: a row whose
                    // type is conditional makes List build every row to count them.
                    if let pane {
                        ForEach(notes, id: \.listRowID) { note in
                            noteRow(
                                note,
                                Button {
                                    pane.open(.note(note.id))
                                } label: {
                                    NoteRow(note: note, showFolder: false)
                                }
                                .foregroundStyle(Color(uiColor: .label)))
                        }
                    } else {
                        ForEach(notes, id: \.listRowID) { note in
                            noteRow(
                                note,
                                NavigationLink(value: Route.note(note.id)) {
                                    NoteRow(note: note, showFolder: false)
                                })
                        }
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
    }

    /// A folder's rename, move and delete actions: its row's context menu.
    @ViewBuilder
    private func folderMenu(_ child: String) -> some View {
        Button {
            setFolderRenameTarget(child)
        } label: {
            Label(
                localization.localizedText("common.actions.rename"),
                systemImage: "pencil"
            )
        }
        Button {
            folderMoveTarget = child
        } label: {
            Label(
                localization.localizedText(
                    "folders.actions.moveToFolderEllipsis"
                ),
                systemImage: "folder"
            )
        }
        Button(role: .destructive) {
            setFolderDeleteTarget(child)
        } label: {
            Label(
                localization.localizedText(
                    "folders.actions.deleteFolderEllipsis"
                ),
                systemImage: "trash"
            )
        }

    }

    /// A subfolder row: pushes the folder on the phone, picks it in place in a pane.
    @ViewBuilder
    private func folderLink<Content: View>(
        _ child: String, @ViewBuilder label: () -> Content
    ) -> some View {
        if let pane {
            Button {
                pane.selectFolder(child)
            } label: {
                label()
            }
            .foregroundStyle(Color(uiColor: .label))
        } else {
            NavigationLink(value: Route.folder(child), label: label)
        }
    }

    /// A note row's background, identity, swipe actions and menu, around its link.
    private func noteRow<Link: View>(_ note: NoteItem, _ link: Link) -> some View {
        link
            .listRowBackground(
                arrivedNoteIDs.contains(note.id)
                    ? Theme.folderArrivalTint
                    : pane?.openNoteId == note.id ? Theme.selectionFill : Theme.surface
            )
            .accessibilityIdentifier(ListRowID.note(note.id))
            // Keep the row in place until deletion is confirmed.
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                Button {
                    setDeleteTarget(note)
                } label: {
                    Label(
                        localization.localizedText("common.actions.delete"),
                        systemImage: "trash"
                    )
                }
                .tint(Theme.danger)
                Button {
                    moveTarget = note
                } label: {
                    Label(
                        localization.localizedText("common.actions.move"),
                        systemImage: "folder"
                    )
                }
                .tint(Theme.primary)
            }
            .contextMenu {
                Button {
                    moveTarget = note
                } label: {
                    Label(
                        localization.localizedText(
                            "notes.actions.moveToFolderEllipsis"
                        ),
                        systemImage: "folder"
                    )
                }
                Button(role: .destructive) {
                    setDeleteTarget(note)
                } label: {
                    Label(
                        localization.localizedText("common.actions.delete"),
                        systemImage: "trash"
                    )
                }
            }
    }

    var emptyState: some View {
        VStack(spacing: 16) {
            Image(systemName: folder.isEmpty ? "note.text" : "folder")
                .scaledFont(size: 56, relativeTo: .largeTitle)
                .foregroundStyle(Theme.primary)
            Text(
                folder.isEmpty
                    ? localization.localizedText("notes.list.rootEmptyHeading")
                    : localization.localizedText("notes.list.folderEmptyHeading")
            )
            .font(.title2.bold())
            Text(localization.localizedText("notes.list.ios.emptyActionHint"))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A folder row's icon and name. At accessibility sizes the icon sits above the name, which
/// then has the whole row to wrap in instead of breaking a word at the edge.
private struct FolderRowLabel: View {
    let name: String
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 4) {
                icon
                Text(name).font(.headline)
            }
        } else {
            Label {
                Text(name).font(.headline)
            } icon: {
                icon
            }
        }
    }

    private var icon: some View {
        Image(systemName: "folder.fill").foregroundStyle(Theme.primary)
    }
}
