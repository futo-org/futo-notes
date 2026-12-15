import Foundation

/// UserDefaults keys and helpers for the experimental chat settings.
enum ChatSettings {
    static let enabledKey = "futo.experimental.chatEnabled"
    static let modelKey = "futo.experimental.chatModel"
    static let modelContextKey = "futo.experimental.chatModelContext"
    static let systemPromptKey = "futo.experimental.chatSystemPrompt"
    static let recentModelsKey = "futo.experimental.chatRecentModels"
    static let conversationKey = "futo.experimental.chatConversation"
    static let modelSortKey = "futo.experimental.chatModelSort"

    static var enabled: Bool { UserDefaults.standard.bool(forKey: enabledKey) }

    static var model: String {
        get { UserDefaults.standard.string(forKey: modelKey) ?? "" }
        set { UserDefaults.standard.set(newValue, forKey: modelKey) }
    }

    static var modelContext: Int {
        get { UserDefaults.standard.integer(forKey: modelContextKey) }
        set { UserDefaults.standard.set(newValue, forKey: modelContextKey) }
    }

    /// The picker's sort order; Intelligence until another is chosen.
    static var modelSort: ChatModelSort {
        get {
            modelSort(named: UserDefaults.standard.string(forKey: modelSortKey) ?? "")
                ?? .intelligence
        }
        set { UserDefaults.standard.set(name(of: newValue), forKey: modelSortKey) }
    }

    static func modelSort(named name: String) -> ChatModelSort? {
        switch name {
        case "intelligence": .intelligence
        case "agentic": .agentic
        case "multilingual": .multilingual
        case "newest": .newest
        default: nil
        }
    }

    static func name(of sort: ChatModelSort) -> String {
        switch sort {
        case .intelligence: "intelligence"
        case .agentic: "agentic"
        case .multilingual: "multilingual"
        case .newest: "newest"
        }
    }

    /// nil means the built-in default prompt.
    static var systemPrompt: String? {
        let value = UserDefaults.standard.string(forKey: systemPromptKey) ?? ""
        return value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : value
    }

    /// What the Settings editor shows: the custom prompt, or the built-in default.
    static var promptForEditing: String { systemPrompt ?? chatDefaultSystemPrompt() }

    /// Stores the edited text. The default text, or nothing, is stored as "" (use the default).
    static func saveSystemPrompt(_ text: String) {
        let isDefault = text == chatDefaultSystemPrompt()
        let blank = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        UserDefaults.standard.set(isDefault || blank ? "" : text, forKey: systemPromptKey)
    }

    /// Full reset: every chat preference goes, the switch and the custom prompt included.
    static func clearAll() {
        for key in [
            enabledKey, modelKey, modelContextKey, systemPromptKey, recentModelsKey,
            conversationKey,
        ] {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    static func resetSystemPrompt() {
        UserDefaults.standard.set("", forKey: systemPromptKey)
    }
}
