import Foundation

/// Dictation audio exists only while one dictation is recorded and transcribed, as one file in
/// the temporary directory. Compiled into every build: the launch sweep and Full reset clean up
/// after a chat build even in a build that has no chat.
enum ChatDictationFiles {
    private static let prefix = "chat-dictation-"
    private static let pathExtension = "caf"

    static func newRecording(
        in directory: URL = FileManager.default.temporaryDirectory
    ) -> URL {
        directory.appendingPathComponent("\(prefix)\(UUID().uuidString).\(pathExtension)")
    }

    /// Deletes every recording in `directory`. Call only when nothing is recording: at launch,
    /// and in Full reset once chat is retired. Returns the files it could not delete.
    @discardableResult
    static func sweepLeftovers(
        in directory: URL = FileManager.default.temporaryDirectory
    ) -> [URL] {
        let urls =
            (try? FileManager.default.contentsOfDirectory(
                at: directory, includingPropertiesForKeys: nil)) ?? []
        return urls.filter { url in
            guard url.lastPathComponent.hasPrefix(prefix), url.pathExtension == pathExtension
            else { return false }
            do {
                try FileManager.default.removeItem(at: url)
                return false
            } catch {
                return FileManager.default.fileExists(atPath: url.path)
            }
        }
    }
}
