import Foundation
import Testing

@testable import FutoNotesNative

@Suite("CrashReporter pending reports")
struct CrashReporterPendingReportsTests {
    @Test("a pending report comes out scrubbed, and one the scrubber rejects is skipped and kept")
    func pendingReportsAreScrubbedOrSkipped() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("crash-scrub-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let folder = root.appendingPathComponent("Work Stuff", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Data("milk".utf8).write(to: folder.appendingPathComponent("grocery list.md"))
        let crashlogs = root.appendingPathComponent(".crashlogs", isDirectory: true)
        try FileManager.default.createDirectory(at: crashlogs, withIntermediateDirectories: true)

        let notePath = folder.appendingPathComponent("grocery list.md").path
        let report: [String: Any] = [
            "error": "cannot read \(notePath)", "stack": "",
            "route": "/note/Work Stuff/grocery list",
        ]
        try JSONSerialization.data(withJSONObject: report)
            .write(to: crashlogs.appendingPathComponent("crash-1-abcdef12-SIGABRT.json"))
        let rejected = crashlogs.appendingPathComponent("crash-2-abcdef12-SIGABRT.json")
        try Data("[1]".utf8).write(to: rejected)

        let pending = await CrashReporter.loadReports(
            from: crashlogs, vault: NoteVault(notesRoot: root.path))

        #expect(pending.map(\.id) == ["crash-1-abcdef12-SIGABRT.json"])
        #expect(pending.first?.summary == "cannot read <vault>/<folder>/<note>.md")
        #expect(pending.first?.report["route"] as? String == "/note/<note>")
        #expect(FileManager.default.fileExists(atPath: rejected.path))
    }
}
