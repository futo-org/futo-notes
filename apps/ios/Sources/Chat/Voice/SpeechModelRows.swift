import SwiftUI

/// Experimental settings rows for the dictation speech model.
struct SpeechModelRows: View {
    @ObservedObject private var store = SpeechModelStore.shared
    @State private var size: Int64 = 0

    var body: some View {
        Text("Speech model: \(status)")
        switch store.state {
        case .absent, .failed:
            Button("Download (about 480 MB)") { store.download() }
            // A failed or interrupted download leaves files behind.
            if store.hasFiles {
                Button("Delete speech model", role: .destructive) {
                    Task { await store.delete() }
                }
            }
        case .downloading:
            ProgressView()
        case .ready:
            Button("Delete speech model", role: .destructive) {
                Task { await store.delete() }
            }
        }
        if case .failed(let message) = store.state {
            Text(message).font(.footnote).foregroundStyle(.red)
        }
        Text("Speech recognition: NVIDIA Parakeet TDT 0.6B v3 (CC BY 4.0) via FluidAudio (Apache-2.0)")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .task(id: store.state) {
                if store.state == .ready { size = SpeechModelStore.sizeOnDisk() }
            }
    }

    private var status: String {
        switch store.state {
        case .absent: return "Not downloaded"
        case .failed: return "Download failed"
        case .ready:
            let bytes = ByteCountFormatter.string(fromByteCount: size, countStyle: .file)
            return size > 0 ? "Ready (\(bytes))" : "Ready"
        case .downloading(let fraction, let phase):
            guard let fraction else { return "\(phase)…" }
            return "Downloading \(Int(fraction * 100))%"
        }
    }
}
