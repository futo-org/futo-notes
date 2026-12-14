import Testing

@testable import FutoNotesNative

@Suite("ChatFormatting")
struct ChatFormattingTests {
    private func cost(_ usd: Double, priced: UInt32, unpriced: UInt32) -> ChatConversationCost {
        ChatConversationCost(usd: usd, pricedReplies: priced, unpricedReplies: unpriced)
    }

    @Test("a conversation with no finished reply shows no cost")
    func noReplies() {
        #expect(ChatCostText.text(cost(0, priced: 0, unpriced: 0)) == nil)
    }

    @Test("a fully priced conversation shows its sum")
    func priced() {
        #expect(ChatCostText.text(cost(0.01234, priced: 3, unpriced: 0)) == "$0.0123")
    }

    @Test("replies without a cost mark the sum partial")
    func partial() {
        #expect(ChatCostText.text(cost(0.5, priced: 1, unpriced: 2)) == "$0.5000 (partial)")
        #expect(ChatCostText.text(cost(0, priced: 0, unpriced: 1)) == "Cost unknown")
    }

    private func model(_ scores: ChatModelScores) -> ChatModelInfo {
        ChatModelInfo(
            id: "org/m", name: "M", created: 0, contextLength: 0, promptUsdPerMtok: nil,
            completionUsdPerMtok: nil, expirationDate: nil, endpointTags: [],
            huggingFaceId: "org/M", scores: scores)
    }

    @Test("a missing score reads as a dash and the size leads when known")
    func scores() {
        let scored = model(ChatModelScores(intelligence: 47, agentic: nil, multilingual: 63.5))
        #expect(
            ChatModelText.scores(scored, size: "27.8B")
                == "27.8B · Intel 47 · Agentic — · Multi 63.5")
        let unscored = model(ChatModelScores(intelligence: nil, agentic: nil, multilingual: nil))
        #expect(ChatModelText.scores(unscored, size: nil) == "Intel — · Agentic — · Multi —")
    }
}
