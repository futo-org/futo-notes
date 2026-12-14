import SwiftUI

/// The pushed chat screen.
struct ChatView: View {
    @EnvironmentObject private var store: NotesStore
    @EnvironmentObject private var chatHub: ChatHub

    var body: some View {
        if let model = chatHub.current {
            ChatScreen(model: model)
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Theme.background)
                .task { await chatHub.openLast(store: store) }
        }
    }
}

private struct ChatScreen: View {
    @ObservedObject var model: ChatModel
    @EnvironmentObject private var store: NotesStore
    @EnvironmentObject private var chatHub: ChatHub
    @EnvironmentObject private var navigation: AppNavigation
    @AppStorage(ChatSettings.modelKey) private var modelName = ""
    @AppStorage(ChatSettings.modelContextKey) private var modelContext = 0
    @State private var hasKey = ChatKeychain.key() != nil
    @State private var showPicker = false
    @State private var showConversations = false
    @State private var unresolved: String?
    /// Whether the transcript is scrolled to (near) its end; only then does new content follow.
    @State private var nearBottom = true

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ChatTranscriptRows(model: model)
                    if let banner = model.banner {
                        Text(banner).font(.footnote).foregroundStyle(Theme.danger)
                    }
                    if model.working {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                    Color.clear.frame(height: 1).id("bottom")
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
            }
            .scrollDismissesKeyboard(.interactively)
            .onScrollGeometryChange(for: Bool.self) { geometry in
                let end = geometry.contentSize.height + geometry.contentInsets.bottom
                return end - (geometry.contentOffset.y + geometry.containerSize.height) < 120
            } action: { _, isNear in
                nearBottom = isNear
            }
            .onChange(of: model.rows) { _, _ in
                if nearBottom { proxy.scrollTo("bottom", anchor: .bottom) }
            }
            .onAppear { proxy.scrollTo("bottom", anchor: .bottom) }
        }
        .background(Theme.background)
        .safeAreaInset(edge: .bottom) { composer }
        .safeAreaInset(edge: .top, spacing: 0) {
            ChatContextMeter(
                tokens: model.lastContextTokens, context: modelContext,
                cost: ChatCostText.text(model.cost))
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Button {
                    showPicker = true
                } label: {
                    HStack(spacing: 4) {
                        Text(modelName.isEmpty ? "Choose model" : modelName)
                            .font(.headline)
                            .lineLimit(1)
                        Image(systemName: "chevron.down").font(.caption)
                    }
                }
                .tint(Theme.primary)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    showConversations = true
                } label: {
                    Image(systemName: "list.bullet")
                }
                .tint(Theme.primary)
                .accessibilityLabel("Conversations")
                Button {
                    chatHub.startNew(store: store)
                } label: {
                    Image(systemName: "square.and.pencil")
                }
                .tint(Theme.primary)
                .accessibilityLabel("New chat")
            }
        }
        .sheet(isPresented: $showConversations) {
            ConversationList().environmentObject(chatHub).environmentObject(store)
        }
        .sheet(isPresented: $showPicker) {
            ModelPicker().environmentObject(chatHub)
        }
        .onChange(of: navigation.sheet) { _, _ in hasKey = ChatKeychain.key() != nil }
        .puppetVerbs { puppetVerbs }
        .environment(
            \.openURL,
            OpenURLAction { url in
                guard let target = Self.noteTarget(url) else { return .systemAction }
                Task {
                    if let id = await model.resolve(target) {
                        navigation.path.append(.note(id))
                    } else {
                        unresolved = target
                    }
                }
                return .handled
            }
        )
        .alert(
            "No note matches [[\(unresolved ?? "")]]",
            isPresented: Binding(
                get: { unresolved != nil }, set: { if !$0 { unresolved = nil } })
        ) {
            Button("OK", role: .cancel) {}
        }
    }

    /// What a person could do on this screen right now. The Settings sheet covers it; the
    /// sheets it opens itself register their own, modal.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        guard navigation.sheet == nil else { return [] }
        var verbs = [
            PuppetVerbs.Verb("NewChat") { chatHub.startNew(store: store) },
            PuppetVerbs.Verb("OpenConversations") { showConversations = true },
            PuppetVerbs.Verb("OpenModelPicker") { showPicker = true },
        ]
        if hasKey && !modelName.isEmpty && model.phase != .awaitingApproval {
            if model.working {
                verbs.append(PuppetVerbs.Verb("StopChat") { model.stop() })
            } else {
                verbs.append(
                    PuppetVerbs.Verb("SendChatMessage", required: ["text"]) { arguments in
                        let text = (arguments["text"] as? String) ?? ""
                        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        else { throw PuppetVerbRefusal(400, "text is empty") }
                        model.draft = text
                        model.send()
                        if let banner = model.banner { throw PuppetVerbRefusal(409, banner) }
                        return ["sent": true]
                    })
            }
        }
        if !model.working, canResume {
            verbs.append(PuppetVerbs.Verb("RetryChat") { model.resume() })
        }
        if !model.working, !appliedProposalIds.isEmpty {
            verbs.append(
                PuppetVerbs.Verb("UndoProposal", required: ["id"]) { arguments in
                    let id = (arguments["id"] as? String) ?? ""
                    guard appliedProposalIds.contains(id) else {
                        throw PuppetVerbRefusal(404, "no applied proposal \(id) to undo")
                    }
                    await model.undo(proposalId: id)
                    if let banner = model.banner { throw PuppetVerbRefusal(409, banner) }
                    return ["id": id]
                })
        }
        return verbs
    }

    /// The proposals whose card shows Undo.
    private var appliedProposalIds: [String] {
        model.rows.compactMap { row in
            guard case .proposal(let card) = row, case .applied = card.status else { return nil }
            return card.proposal.id
        }
    }

    /// The session is paused at the call limit, or the last row is an interrupted reply or a
    /// failure: the rows that carry a Continue or Retry button.
    private var canResume: Bool {
        if model.continuableRowId != nil { return true }
        return switch model.rows.last {
        case .reply(let reply): reply.end == .interrupted
        case .failure, .paused: true
        default: false
        }
    }

    private static func noteTarget(_ url: URL) -> String? {
        let text = url.absoluteString
        guard text.hasPrefix(ChatMarkdownText.noteScheme) else { return nil }
        return String(text.dropFirst(ChatMarkdownText.noteScheme.count)).removingPercentEncoding
    }

    @ViewBuilder
    private var composer: some View {
        if !hasKey {
            banner("Add your OpenRouter key in Settings → Experimental") {
                navigation.sheet = .settings
            }
        } else if modelName.isEmpty {
            banner("Choose a model") { showPicker = true }
        } else {
            HStack(alignment: .bottom, spacing: 8) {
                TextField(
                    model.phase == .awaitingApproval
                        ? "Approve or reject the proposal first" : "Ask about your notes",
                    text: $model.draft, axis: .vertical
                )
                .lineLimit(1...6)
                .textFieldStyle(.roundedBorder)
                #if FUTO_CHAT
                    // Rebuilt per conversation: a transcript still being made when the chat
                    // switches belongs to the old one and is dropped, not typed into this one.
                    MicButton(text: $model.draft)
                        .id(model.conversationId)
                #endif
                if model.working {
                    Button {
                        model.stop()
                    } label: {
                        Image(systemName: "stop.circle.fill").font(.system(size: 32))
                    }
                    .tint(Theme.primary)
                    .accessibilityLabel("Stop")
                } else {
                    Button {
                        model.send()
                    } label: {
                        Image(systemName: "arrow.up.circle.fill").font(.system(size: 32))
                    }
                    .tint(Theme.primary)
                    .disabled(
                        model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            || model.phase == .awaitingApproval
                    )
                    .accessibilityLabel("Send")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(.bar)
        }
    }

    private func banner(_ text: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(text)
                .padding(12)
                .frame(maxWidth: .infinity)
        }
        .buttonStyle(.borderedProminent)
        .tint(Theme.primary)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
    }
}
