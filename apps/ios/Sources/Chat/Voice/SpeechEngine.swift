import FluidAudio

/// Link spike for the FluidAudio package. Replaced by the real speech engine.
enum SpeechEngine {
    static let requiredModelNames = AsrModels.requiredModelNames
    static let modelVersion = AsrModelVersion.v3
}
