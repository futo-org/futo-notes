import Foundation

/// What the chat model reads from the rest of the app before it acts: the chat settings and
/// key, today's date, and whether note editors have finished saving.
extension ChatModel {
    /// Hands the session the current key, model, system prompt and date before a run.
    func configure() {
        session.setConfig(
            config: ChatConfig(
                apiKey: ChatKeychain.key() ?? "", model: ChatSettings.model,
                systemPrompt: ChatSettings.systemPrompt, today: Self.todayText()))
    }

    private static func todayText() -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "EEEE, d MMMM yyyy (yyyy-MM-dd)"
        return formatter.string(from: Date())
    }

    /// Polls like `DuoPagesView.closeEditor`: a note's editor may still be saving after Back.
    func waitForEditorsToSettle() async -> Bool {
        for _ in 0..<50 {
            if TextFirstLeaves.unsettled == 0 { return true }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return TextFirstLeaves.unsettled == 0
    }
}
