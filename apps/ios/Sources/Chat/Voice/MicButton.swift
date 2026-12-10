import SwiftUI

/// The composer's dictation button: tap to record, tap again to stop and transcribe into `text`.
struct MicButton: View {
    @Binding var text: String
    @StateObject private var recorder = VoiceRecorder()
    @ObservedObject private var models = SpeechModelStore.shared
    @State private var askToDownload = false

    var body: some View {
        Button(action: tap) { icon }
            .tint(recorder.state == .recording ? .red : Theme.primary)
            .frame(width: 32, height: 32)
            .accessibilityLabel(recorder.state == .recording ? "Stop dictation" : "Dictate")
            .onDisappear { recorder.cancel() }
            .alert("Download the speech model (about 480 MB)?", isPresented: $askToDownload) {
                Button("Download") { models.download() }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Dictation runs on this device. The model downloads once and can be deleted in Settings.")
            }
            .alert(
                "Dictation",
                isPresented: Binding(
                    get: { failure != nil }, set: {
                        if !$0 {
                            recorder.clearFailure()
                            models.clearFailure()
                        }
                    })
            ) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(failure ?? "")
            }
    }

    @ViewBuilder
    private var icon: some View {
        if let fraction = downloadFraction {
            ProgressView(value: fraction)
                .progressViewStyle(.circular)
        } else if models.isDownloading || recorder.state == .transcribing {
            ProgressView()
        } else if recorder.state == .recording {
            Image(systemName: "stop.circle.fill").font(.system(size: 28))
        } else if failure != nil {
            Image(systemName: "mic.slash").font(.system(size: 22))
        } else {
            Image(systemName: "mic").font(.system(size: 22))
        }
    }

    private var downloadFraction: Double? {
        if case .downloading(let fraction, _) = models.state { return fraction }
        return nil
    }

    private var failure: String? {
        if case .failed(let message) = recorder.state { return message }
        if case .failed(let message) = models.state { return message }
        return nil
    }

    private func tap() {
        switch recorder.state {
        case .recording:
            Task {
                if let spoken = await recorder.stopAndTranscribe() { insert(spoken) }
            }
        case .transcribing:
            break
        case .idle, .failed:
            recorder.clearFailure()
            if models.isDownloading { return }
            if models.state == .ready {
                Task { await recorder.start() }
            } else {
                askToDownload = true
            }
        }
    }

    private func insert(_ spoken: String) {
        let separator = text.isEmpty || text.last?.isWhitespace == true ? "" : " "
        text += separator + spoken
    }
}
