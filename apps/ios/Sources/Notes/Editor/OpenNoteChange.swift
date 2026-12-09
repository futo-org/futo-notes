import Foundation

struct OpenNoteChange: Equatable {
    var updatedIds: Set<String>
    var deletedIds: Set<String>
    var renamed: [String: String]

    init(summary: SyncSummary) {
        updatedIds = Set(summary.updatedIds)
        deletedIds = Set(summary.deletedIds)
        renamed = Dictionary(
            summary.renamed.map { ($0.fromId, $0.toId) },
            uniquingKeysWith: { _, latest in latest }
        )
    }

    func affects(_ id: String) -> Bool {
        updatedIds.contains(id) || deletedIds.contains(id) || renamed[id] != nil
    }
}
