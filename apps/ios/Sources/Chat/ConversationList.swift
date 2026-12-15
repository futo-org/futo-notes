import SwiftUI

/// The saved conversations: tap to open, swipe to delete, New chat.
struct ConversationList: View {
    @EnvironmentObject private var store: NotesStore
    @EnvironmentObject private var chatHub: ChatHub
    @Environment(\.dismiss) private var dismiss
    @State private var entries: [ChatConversationEntry] = []
    @State private var loaded = false

    var body: some View {
        NavigationStack {
            Group {
                if entries.isEmpty {
                    Text(loaded ? "No saved conversations yet." : "Loading…")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List {
                        ForEach(entries) { entry in
                            Button {
                                Task { await chatHub.openConversation(id: entry.id, store: store) }
                                dismiss()
                            } label: {
                                row(entry)
                            }
                            .swipeActions {
                                Button("Delete", role: .destructive) { delete(entry) }
                            }
                        }
                    }
                }
            }
            .background(Theme.background)
            .navigationTitle("Conversations")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("New chat") {
                        chatHub.startNew(store: store)
                        dismiss()
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .task { await load() }
        .puppetVerbs(modal: true) { puppetVerbs }
    }

    /// The sheet covers everything, so these are all a person can reach while it is up.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        [
            PuppetVerbs.Verb("DismissDialog") { dismiss() },
            PuppetVerbs.Verb("NewChat") {
                chatHub.startNew(store: store)
                dismiss()
            },
            PuppetVerbs.Verb("OpenConversation", required: ["id"]) { arguments in
                let id = (arguments["id"] as? String) ?? ""
                guard entries.contains(where: { $0.id == id }) else {
                    throw PuppetVerbRefusal(404, "no saved conversation \(id)")
                }
                Task { await chatHub.openConversation(id: id, store: store) }
                dismiss()
                return ["id": id]
            },
        ]
    }

    private func row(_ entry: ChatConversationEntry) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(entry.title).foregroundStyle(.primary).lineLimit(2)
            Text(
                ([
                    Date(timeIntervalSince1970: Double(entry.updatedMs) / 1000)
                        .formatted(date: .abbreviated, time: .shortened)
                ] + [ChatCostText.text(entry.cost)].compactMap { $0 })
                .joined(separator: " · ")
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }

    private func load() async {
        entries = await Task.detached { ChatConversationFiles.list() }.value
        loaded = true
    }

    private func delete(_ entry: ChatConversationEntry) {
        chatHub.deleteConversation(id: entry.id, store: store)
        entries.removeAll { $0.id == entry.id }
    }
}
