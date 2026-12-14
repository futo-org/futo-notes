import Testing

@testable import FutoNotesNative

/// A fetch_page row says what happened to the page, not just that it was asked for.
@Suite("Chat tool row label")
struct ChatToolRowLabelTests {
    private static func fetch(_ result: String?) -> ChatToolRow {
        ChatToolRow(
            id: "row", callId: "c1", name: "fetch_page",
            arguments: #"{"url":"https://example.com/a"}"#, result: result)
    }

    @Test("fetch_page reads as running, read, stopped or failed")
    func fetchPageStates() {
        #expect(ChatToolRowView.label(for: Self.fetch(nil)) == "Reading example.com…")
        #expect(
            ChatToolRowView.label(
                for: Self.fetch(#"{"url":"https://example.com/a","title":null,"text":"hi"}"#))
                == "Read example.com")
        #expect(
            ChatToolRowView.label(
                for: Self.fetch(#"{"status":"cancelled","reason":"The user stopped the run."}"#))
                == "Stopped reading example.com")
        #expect(
            ChatToolRowView.label(
                for: Self.fetch(
                    #"{"error":"could not fetch https://example.com/a: the server answered HTTP 404"}"#
                )) == "Could not read example.com")
        #expect(ChatToolRowView.label(for: Self.fetch("not json")) == "Could not read example.com")
    }

    @Test("other tools show name(args)")
    func otherTools() {
        let row = ChatToolRow(
            id: "row", callId: "c1", name: "read_note", arguments: #"{"id":"Plan"}"#, result: nil)
        #expect(ChatToolRowView.label(for: row) == #"read_note({"id":"Plan"})"#)
    }
}
