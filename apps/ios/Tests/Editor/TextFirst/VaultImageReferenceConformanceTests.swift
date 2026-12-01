#if DEBUG
    import Foundation
    import Testing

    @testable import FutoNotesNative

    private final class VaultImageGoldensToken {}

    /// The image-reference goldens every shell is held to
    /// (`tests/conformance/vault-image-references.json`, bundled by project.yml, GH #65).
    @Suite @MainActor
    struct VaultImageReferenceConformanceTests {
        /// The shared goldens (`tests/conformance/vault-image-references.json`, GH #65): a
        /// destination the engine does not call remote resolves to exactly the golden file.
        @Test func theLoaderResolvesTheSharedGoldens() throws {
            let url = try #require(
                Bundle(for: VaultImageGoldensToken.self).url(
                    forResource: "vault-image-references", withExtension: "json"))
            let fixture = try #require(
                try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
            let cases = try #require(fixture["cases"] as? [[String: Any]])
            #expect(cases.count > 20)
            let h = TextFirstHarness("x")
            let loader = h.controller.images.loader
            for testCase in cases {
                let reference = try #require(testCase["reference"] as? String)
                guard !reference.hasPrefix("http") else { continue }
                let expected = (testCase["file"] as? String).map {
                    loader.root.appendingPathComponent($0).standardizedFileURL.path
                }
                #expect(loader.resolve(reference)?.path == expected, "\(reference)")
            }
        }
    }
#endif
