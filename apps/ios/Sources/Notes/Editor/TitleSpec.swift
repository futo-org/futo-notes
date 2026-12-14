import Foundation

/// What the live title field filters while typing, read once from the Rust title rules
/// (futo-notes-model, through UniFFI): the characters `validateTitle` rejects (`< > : " /
/// \ | ? *` and the C0, DEL and C1 controls) and the length cap. Authoritative validation
/// and its messages still come from `validateTitle`.
enum TitleSpec {
    static let forbiddenScalars: CharacterSet = {
        var set = CharacterSet()
        for value in forbiddenTitleCharacters() {
            if let scalar = Unicode.Scalar(value) { set.insert(scalar) }
        }
        return set
    }()

    /// Max title length (UTF-16 units).
    static let maxLength = Int(maxTitleLength())
}
