#if FUTO_CHAT
    import FluidAudio
    import Foundation
    import UIKit

    /// Parakeet TDT v3 through FluidAudio. Loads the downloaded model on first use.
    actor SpeechEngine {
        static let shared = SpeechEngine()

        private var manager: AsrManager?
        /// Bumped by `unload()`, so a load that was in flight then does not keep its model.
        private var generation = 0

        private init() {
            // About 480 MB of CoreML models: free them when the app has no use for them or the system wants memory.
            for name in [
                UIApplication.didReceiveMemoryWarningNotification,
                UIApplication.didEnterBackgroundNotification,
            ] {
                NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) {
                    _ in
                    Task { await SpeechEngine.shared.unload() }
                }
            }
        }

        func transcribe(_ audio: URL) async throws -> String {
            let manager = try await loadedManager()
            var state = TdtDecoderState.make(decoderLayers: await manager.decoderLayerCount)
            return try await manager.transcribe(audio, decoderState: &state).text
        }

        /// Drops the loaded model, e.g. before its files are deleted; the next dictation loads it again.
        func unload() {
            manager = nil
            generation += 1
        }

        /// The caller that started a load still gets its model; it is cached only if nothing
        /// unloaded meanwhile.
        private func loadedManager() async throws -> AsrManager {
            if let manager { return manager }
            let started = generation
            let models = try await AsrModels.load(
                from: SpeechModelStore.modelDirectory, version: .v3)
            let fresh = AsrManager(config: .default)
            try await fresh.loadModels(models)
            if generation == started { manager = fresh }
            return fresh
        }
    }
#endif
