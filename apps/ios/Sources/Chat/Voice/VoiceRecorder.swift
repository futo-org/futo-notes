import AVFoundation
import Foundation

/// Records one dictation to a temporary file, transcribes it on device, and always deletes the file.
@MainActor
final class VoiceRecorder: ObservableObject {
    enum State: Equatable {
        case idle, recording, transcribing
        case failed(String)
    }

    @Published private(set) var state: State = .idle
    private var recorder: AVAudioRecorder?

    func start() async {
        guard await AVAudioApplication.requestRecordPermission() else {
            state = .failed("Microphone access is off for FUTO Notes. You can turn it on in Settings.")
            return
        }
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("chat-dictation-\(UUID().uuidString).caf")
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.record)
            try session.setActive(true)
            let settings: [String: Any] = [
                AVFormatIDKey: kAudioFormatLinearPCM,
                AVSampleRateKey: 16000,
                AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 16,
            ]
            let recorder = try AVAudioRecorder(url: file, settings: settings)
            guard recorder.record() else { throw RecorderError.notStarted }
            self.recorder = recorder
            state = .recording
        } catch {
            finish(file)
            state = .failed("Couldn't start recording: \(error.localizedDescription)")
        }
    }

    /// Stops recording and returns the transcript, or nil if it failed (see `state`).
    func stopAndTranscribe() async -> String? {
        guard let recorder else { return nil }
        let file = recorder.url
        recorder.stop()
        self.recorder = nil
        defer { finish(file) }
        state = .transcribing
        do {
            let text = try await SpeechEngine.shared.transcribe(file)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else {
                state = .failed("No speech was heard.")
                return nil
            }
            state = .idle
            return text
        } catch {
            state = .failed("Couldn't transcribe: \(error.localizedDescription)")
            return nil
        }
    }

    /// Abandons a recording in progress, e.g. when the screen goes away.
    func cancel() {
        guard let recorder else { return }
        let file = recorder.url
        recorder.stop()
        self.recorder = nil
        finish(file)
        state = .idle
    }

    func clearFailure() {
        if case .failed = state { state = .idle }
    }

    private func finish(_ file: URL) {
        try? FileManager.default.removeItem(at: file)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private enum RecorderError: LocalizedError {
        case notStarted
        var errorDescription: String? { "the recorder did not start" }
    }
}
