import Foundation

/// Full reset could not stop chat's work on the notes in time, so it wiped nothing.
struct ChatStillApplyingError: Error {}

@MainActor
func performFullReset(
    retireChat: () async -> Bool = { true },
    beginStoreReset: () -> Void = {},
    disconnectSync: () async -> Void,
    resetStore: () async throws -> Void,
    clearLicense: () -> Void,
    clearChat: @MainActor () throws -> Void = { try clearChatData() },
    resetIcon: () async -> Void = {}
) async throws {
    // Chat first: no new apply or undo is admitted, and the ones already writing notes finish,
    // before anything is wiped, so none of them can land after the reset. If one does not
    // finish in time, nothing has been touched yet and the reset stops here.
    guard await retireChat() else { throw ChatStillApplyingError() }
    // Disconnect joins the live task and clears the saved credential before
    // the vault disappears, so an in-flight cycle cannot restore deleted data.
    beginStoreReset()
    await disconnectSync()
    try await resetStore()
    // The license is a preference, and Full reset wipes preferences
    // (docs/spec/license.md § Storage). Last because it touches nothing the
    // two steps above depend on, and it cannot fail. A throwing resetStore
    // skips it: the reset did not finish, so the preferences it wipes stay.
    clearLicense()
    // The saved chats, the OpenRouter key and any dictation audio are app data outside the
    // vault, so the vault reset does not reach them. A failure here (the Keychain refused)
    // fails the reset, so the user is told rather than left with a key they think is gone.
    try clearChat()
    await resetIcon()
}

/// Dictation recordings Full reset could not delete.
struct ChatAudioNotClearedError: Error {
    let files: [URL]
}

/// Every piece of chat data outside the vault: conversations, dictation audio, the key and the
/// chat preferences. Compiled into every build: an App Store install can inherit a TestFlight
/// install's chats and key. Every step runs; the first failure is thrown after them all.
@MainActor
func clearChatData(
    conversations: () throws -> Void = ChatConversationFiles.clearAll,
    dictation: () throws -> [URL] = { try ChatDictationFiles.sweepLeftovers() },
    key: () throws -> Void = ChatKeychain.clear,
    preferences: () -> Void = ChatSettings.clearAll
) throws {
    var failure: Error?
    do { try conversations() } catch { failure = failure ?? error }
    do {
        let audio = try dictation()
        if !audio.isEmpty { failure = failure ?? ChatAudioNotClearedError(files: audio) }
    } catch { failure = failure ?? error }
    do { try key() } catch { failure = failure ?? error }
    preferences()
    if let failure { throw failure }
}
