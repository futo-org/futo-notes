import FluidAudio
import Foundation

/// Parakeet TDT v3 through FluidAudio. Loads the downloaded model on first use.
actor SpeechEngine {
    static let shared = SpeechEngine()

    private var manager: AsrManager?

    func transcribe(_ audio: URL) async throws -> String {
        let manager = try await loadedManager()
        var state = TdtDecoderState.make(decoderLayers: await manager.decoderLayerCount)
        return try await manager.transcribe(audio, decoderState: &state).text
    }

    /// Drops the loaded model, e.g. before its files are deleted.
    func unload() { manager = nil }

    private func loadedManager() async throws -> AsrManager {
        if let manager { return manager }
        let models = try await AsrModels.load(from: SpeechModelStore.modelDirectory, version: .v3)
        let fresh = AsrManager(config: .default)
        try await fresh.loadModels(models)
        manager = fresh
        return fresh
    }
}
