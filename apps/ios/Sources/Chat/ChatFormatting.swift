import Foundation

/// The picker's compact line of a model's size and scores.
enum ChatModelText {
    /// "27.8B · Intel 47 · Agentic — · Multi 63": the size only when known, "—" for no score,
    /// Agentic only when `agentic` (some listed model has that score).
    static func scores(_ model: ChatModelInfo, size: String?, agentic: Bool) -> String {
        var scores = ["Intel \(score(model.scores.intelligence))"]
        if agentic { scores.append("Agentic \(score(model.scores.agentic))") }
        scores.append("Multi \(score(model.scores.multilingual))")
        return ([size].compactMap { $0 } + scores).joined(separator: " · ")
    }

    /// Whether the Agentic sort and score are shown: only once some listed model has one.
    static func agenticShown(_ models: [ChatModelInfo]) -> Bool {
        models.contains { $0.scores.agentic != nil }
    }

    /// The sort the picker uses: a saved Agentic falls back to Intelligence while hidden.
    static func shownSort(_ sort: ChatModelSort, models: [ChatModelInfo]) -> ChatModelSort {
        sort == .agentic && !agenticShown(models) ? .intelligence : sort
    }

    static func score(_ value: Double?) -> String {
        guard let value else { return "—" }
        return value == value.rounded() ? String(Int(value)) : String(format: "%.1f", value)
    }
}

/// A conversation's total cost, as the chat header and the conversation list show it.
enum ChatCostText {
    /// nil when no reply has finished; "$0.0123", with " (partial)" when some replies have no
    /// cost; "Cost unknown" when none has one.
    static func text(_ cost: ChatConversationCost) -> String? {
        if cost.pricedReplies == 0 {
            return cost.unpricedReplies == 0 ? nil : "Cost unknown"
        }
        let sum = String(format: "$%.4f", cost.usd)
        return cost.unpricedReplies == 0 ? sum : sum + " (partial)"
    }
}
