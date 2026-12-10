import AVFoundation
import Foundation

/// Records one dictation to a temporary file, transcribes it on device, and always deletes the file.
@MainActor
final class VoiceRecorder: ObservableObject {
    enum State: Equatable {
        case idle, starting, recording, transcribing
        case failed(String)
    }

    @Published private(set) var state: State = .idle
    /// The latest transcript, until the view takes it with `takeTranscript()`.
    @Published private(set) var transcript: String?
    private var recorder: AVAudioRecorder?
    private var startAttempt = 0
    private var previousSession:
        (AVAudioSession.Category, AVAudioSession.Mode, AVAudioSession.CategoryOptions)?
    private static var sweptLeftovers = false

    init() {
        // A recording the OS cut short (the app was killed) leaves its file behind; nothing is recording yet.
        guard !Self.sweptLeftovers else { return }
        Self.sweptLeftovers = true
        let directory = FileManager.default.temporaryDirectory
        for url
            in (try? FileManager.default.contentsOfDirectory(
                at: directory, includingPropertiesForKeys: nil)) ?? []
        where url.lastPathComponent.hasPrefix("chat-dictation-") && url.pathExtension == "caf" {
            try? FileManager.default.removeItem(at: url)
        }
    }

    func start() async {
        guard state == .idle else { return }
        state = .starting
        startAttempt += 1
        let attempt = startAttempt
        let allowed = await AVAudioApplication.requestRecordPermission()
        // A cancel (or a newer start) during the permission wait voids this one.
        guard attempt == startAttempt, state == .starting else { return }
        guard allowed else {
            state = .failed(
                "Microphone access is off for FUTO Notes. You can turn it on in Settings.")
            return
        }
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("chat-dictation-\(UUID().uuidString).caf")
        do {
            let session = AVAudioSession.sharedInstance()
            previousSession = (session.category, session.mode, session.categoryOptions)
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
            try? FileManager.default.removeItem(at: file)
            endSession()
            state = .failed("Couldn't start recording: \(error.localizedDescription)")
        }
    }

    /// Stops recording and transcribes it; the text arrives in `transcript`, or `state` says why not.
    func stopAndTranscribe() async {
        guard let recorder else { return }
        let file = recorder.url
        recorder.stop()
        self.recorder = nil
        // Recording is over: give the audio session back before the (slow) transcription.
        endSession()
        defer { try? FileManager.default.removeItem(at: file) }
        state = .transcribing
        do {
            let text = try await SpeechEngine.shared.transcribe(file)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else {
                state = .failed("No speech was heard.")
                return
            }
            state = .idle
            transcript = text
        } catch {
            state = .failed("Couldn't transcribe: \(error.localizedDescription)")
        }
    }

    func takeTranscript() -> String? {
        defer { transcript = nil }
        return transcript
    }

    /// Abandons a recording in progress, e.g. when the screen goes away, the app is backgrounded
    /// or a call interrupts. Also voids a start that is still waiting for microphone permission.
    func cancel() {
        guard state == .starting || state == .recording else { return }
        startAttempt += 1
        if let recorder {
            let file = recorder.url
            recorder.stop()
            self.recorder = nil
            try? FileManager.default.removeItem(at: file)
            endSession()
        }
        state = .idle
    }

    func clearFailure() {
        if case .failed = state { state = .idle }
    }

    /// Puts the audio session back as it was found and lets other apps' audio resume.
    private func endSession() {
        let session = AVAudioSession.sharedInstance()
        try? session.setActive(false, options: .notifyOthersOnDeactivation)
        if let (category, mode, options) = previousSession {
            try? session.setCategory(category, mode: mode, options: options)
            previousSession = nil
        }
    }

    private enum RecorderError: LocalizedError {
        case notStarted
        var errorDescription: String? { "the recorder did not start" }
    }
}
