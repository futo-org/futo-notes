import Foundation

/// One steady 0...1 figure for FluidAudio's download progress.
///
/// FluidAudio reports the download as 0...0.5 and compiling as 0.5...1, and `AsrModels.download` runs
/// one load per model, each starting again at 0. Rescaling the download half and keeping the
/// high-water mark gives a number that reaches 100% and never goes back.
struct SpeechDownloadProgress {
    private(set) var fraction = 0.0

    /// Feeds one `.downloading` report; returns the figure to show.
    mutating func downloading(_ reported: Double) -> Double {
        fraction = max(fraction, min(1, max(0, reported / 0.5)))
        return fraction
    }
}
