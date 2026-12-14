import Testing

@testable import FutoNotesNative

/// The caption under the chat toggle is the only disclosure of where chat data goes.
@Suite("Experimental settings caption")
struct ExperimentalSettingsCaptionTests {
    @Test("says notes, searches and page content go to OpenRouter")
    func disclosesEveryDestination() {
        let caption = ExperimentalSettingsSection.caption
        #expect(caption.contains("Notes the agent reads are sent to OpenRouter"))
        #expect(caption.contains("Exa"))
        #expect(caption.contains("$0.007"))
        #expect(caption.contains("those sites see your IP address"))
        #expect(caption.contains("what the agent reads from them is sent to OpenRouter"))
    }
}
