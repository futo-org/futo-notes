import Testing

@testable import FutoNotesNative

@Suite("SpeechDownloadProgress")
struct SpeechDownloadProgressTests {
    @Test("the download half of FluidAudio's progress fills the whole bar")
    func rescalesDownloadHalf() {
        var progress = SpeechDownloadProgress()
        #expect(progress.downloading(0.25) == 0.5)
        #expect(progress.downloading(0.5) == 1)
    }

    @Test("a later model that starts again at zero does not move the bar back")
    func neverGoesBack() {
        var progress = SpeechDownloadProgress()
        _ = progress.downloading(0.4)
        #expect(progress.downloading(0) == 0.8)
    }
}
