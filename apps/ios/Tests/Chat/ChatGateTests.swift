import MarketplaceKit
import Testing

@testable import FutoNotesNative

/// Chat reaches TestFlight and debug builds only (docs/spec/chat-with-notes.md). A stable
/// archive compiles chat's entry points out (`FUTO_CHAT` is empty there); these pin the
/// runtime half that a TestFlight-built binary adds.
@MainActor
@Suite("Chat gate")
struct ChatGateTests {
    @Test("a release build offers chat only on a TestFlight install")
    func onlyTestFlight() {
        #expect(ChatGate.allows(.testFlight))
        // App Review runs the App Store binary, so this covers the reviewer too.
        #expect(!ChatGate.allows(.appStore))
        // Development, ad hoc, enterprise and re-signed installs.
        #expect(!ChatGate.allows(.other))
        #expect(!ChatGate.allows(.marketplace("com.example.store")))
    }

    @Test("no answer from the system keeps chat hidden")
    func failsClosed() {
        #expect(!ChatGate.allows(nil))
    }

    @Test("a debug build offers chat without asking")
    func debugBuild() {
        #expect(ChatGate.shared.isAvailable)
    }
}
