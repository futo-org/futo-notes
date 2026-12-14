import SwiftUI

/// The Settings section holding the chat toggle and the OpenRouter key.
struct ExperimentalSettingsSection: View {
    @ObservedObject private var gate = ChatGate.shared
    @EnvironmentObject private var navigation: AppNavigation
    @AppStorage(ChatSettings.enabledKey) private var chatEnabled = false
    @State private var savedKey = ChatKeychain.key()
    @State private var editing = false
    @State private var draft = ""
    @State private var failure: String?
    @State private var prompt = ChatSettings.promptForEditing

    /// The whole disclosure of where chat data goes; there is no separate consent step.
    static let caption =
        "Notes the agent reads are sent to OpenRouter with your key. Web searches go through OpenRouter to Exa, which keeps them under its own policy: zero-retention routing does not cover them, and each search costs $0.007. Pages the agent opens load straight from this device, so those sites see your IP address, and what the agent reads from them is sent to OpenRouter like notes."

    var body: some View {
        if gate.isAvailable {
            Section("Experimental") {
                Toggle("Chat with notes", isOn: $chatEnabled)
                    .puppetVerbs { puppetVerbs }
                    .onChange(of: chatEnabled) { _, enabled in
                        guard !enabled else { return }
                        NotificationCenter.default.post(name: .chatStopRequested, object: nil)
                        navigation.path.removeAll { $0 == .chat }
                    }
                Text(Self.caption)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                keyRow
                promptEditor
                if let failure {
                    Text(failure).font(.footnote).foregroundStyle(.red)
                }
                #if FUTO_CHAT
                    SpeechModelRows()
                #endif
            }
        }
    }

    /// The toggle. There is no verb for the key, so a key never reaches a puppet log.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        // The Sync sheet covers Settings without making it disappear.
        guard navigation.sheet == .settings else { return [] }
        return [
            PuppetVerbs.Verb("SetChatEnabled", required: ["enabled"], booleans: ["enabled"]) {
                arguments in
                chatEnabled = (arguments["enabled"] as? Bool) ?? false
                return ["enabled": chatEnabled]
            }
        ]
    }

    @ViewBuilder
    private var promptEditor: some View {
        Text("System prompt")
        TextEditor(text: $prompt)
            .font(.footnote)
            .frame(minHeight: 160)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .accessibilityIdentifier("chat-system-prompt")
            .onChange(of: prompt) { _, text in ChatSettings.saveSystemPrompt(text) }
        Button("Reset to default") {
            ChatSettings.resetSystemPrompt()
            prompt = ChatSettings.promptForEditing
        }
        .disabled(prompt == chatDefaultSystemPrompt())
    }

    @ViewBuilder
    private var keyRow: some View {
        if let savedKey, !editing {
            Text("Key saved (…\(savedKey.suffix(4)))")
            Button("Replace") {
                draft = ""
                editing = true
            }
            Button("Clear", role: .destructive) {
                // Stop the run first: it read the key when it started.
                NotificationCenter.default.post(name: .chatStopRequested, object: nil)
                do {
                    try ChatKeychain.clear()
                    failure = nil
                } catch {
                    failure = "\(error)"
                }
                // What the Keychain holds now, so a failed clear still shows the saved key.
                self.savedKey = ChatKeychain.key()
            }
        } else {
            SecureField("OpenRouter key", text: $draft)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            Button("Save") {
                let trimmed = draft.trimmingCharacters(in: .whitespacesAndNewlines)
                do {
                    try ChatKeychain.save(trimmed)
                    savedKey = trimmed
                    draft = ""
                    editing = false
                    failure = nil
                } catch {
                    failure = "\(error)"
                }
            }
            .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }
}
