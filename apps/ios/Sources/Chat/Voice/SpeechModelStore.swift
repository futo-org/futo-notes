#if FUTO_CHAT
    import FluidAudio
    import Foundation
    import UIKit

    /// The on-device speech model: where it lives, its download and its deletion.
    @MainActor
    final class SpeechModelStore: ObservableObject {
        static let shared = SpeechModelStore()

        enum State: Equatable {
            case absent
            /// `fraction` is nil while listing files or compiling, which have no byte progress.
            case downloading(fraction: Double?, phase: String)
            case ready
            case failed(String)
        }

        @Published private(set) var state: State
        private var progress = SpeechDownloadProgress()

        /// FluidAudio keeps the files in a sibling of this URL named for the repo (`parakeet-tdt-0.6b-v3`), so the
        /// last component must be exactly that or `sizeOnDisk` looks in the wrong folder.
        nonisolated static var modelDirectory: URL {
            root.appendingPathComponent("parakeet-tdt-0.6b-v3", isDirectory: true)
        }
        nonisolated private static var root: URL {
            URL.applicationSupportDirectory.appendingPathComponent("speech", isDirectory: true)
        }

        private init() {
            state = AsrModels.modelsExist(at: Self.modelDirectory, version: .v3) ? .ready : .absent
        }

        var isDownloading: Bool {
            if case .downloading = state { return true }
            return false
        }

        func download() {
            guard !isDownloading else { return }
            progress = SpeechDownloadProgress()
            state = .downloading(fraction: nil, phase: "Preparing")
            UIApplication.shared.isIdleTimerDisabled = true
            Task {
                defer { UIApplication.shared.isIdleTimerDisabled = false }
                do {
                    try FileManager.default.createDirectory(
                        at: Self.root, withIntermediateDirectories: true)
                    Self.excludeFromBackup(Self.root)
                    _ = try await AsrModels.download(to: Self.modelDirectory, version: .v3) {
                        [weak self] progress in
                        Task { @MainActor in self?.apply(progress) }
                    }
                    Self.excludeFromBackup(Self.modelDirectory)
                    state = .ready
                } catch {
                    state = .failed(error.localizedDescription)
                }
            }
        }

        func clearFailure() {
            if case .failed = state { state = .absent }
        }

        func delete() async {
            guard !isDownloading else { return }
            await SpeechEngine.shared.unload()
            try? FileManager.default.removeItem(at: Self.root)
            state = .absent
        }

        /// Whether anything is on disk, including the leftovers of a failed or interrupted download.
        var hasFiles: Bool {
            let names = try? FileManager.default.contentsOfDirectory(atPath: Self.root.path)
            return !(names ?? []).isEmpty
        }

        /// Bytes the model occupies on disk.
        nonisolated static func sizeOnDisk() -> Int64 {
            let files = FileManager.default.enumerator(
                at: modelDirectory, includingPropertiesForKeys: [.totalFileAllocatedSizeKey])
            var total: Int64 = 0
            for case let url as URL in files ?? NSEnumerator() {
                total += Int64(
                    (try? url.resourceValues(forKeys: [.totalFileAllocatedSizeKey]))?
                        .totalFileAllocatedSize ?? 0)
            }
            return total
        }

        private func apply(_ report: DownloadProgress) {
            // A late callback must not overwrite the final state.
            guard isDownloading else { return }
            switch report.phase {
            case .listing:
                state = .downloading(
                    fraction: progress.fraction > 0 ? progress.fraction : nil, phase: "Preparing")
            case .downloading:
                state = .downloading(
                    fraction: progress.downloading(report.fractionCompleted), phase: "Downloading")
            case .compiling:
                state = .downloading(fraction: nil, phase: "Compiling")
            }
        }

        nonisolated private static func excludeFromBackup(_ url: URL) {
            var url = url
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try? url.setResourceValues(values)
        }
    }
#endif
