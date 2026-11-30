//! Rust image extensions are conformance-locked to `packages/editor/src/images.ts`.
//! Moved out of `futo-notes-core` (which re-exports it as `image`) so the editor
//! engine reuses the rules without depending on the filesystem crate.

pub const IMAGE_EXTENSIONS: [&str; 10] = [
    "jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "ico", "avif", "heic",
];

pub fn is_image_filename(filename: &str) -> bool {
    let dot = match filename.rfind('.') {
        Some(idx) => idx,
        None => return false,
    };
    let ext = filename[dot + 1..].to_lowercase();
    IMAGE_EXTENSIONS.contains(&ext.as_str())
}

pub fn is_syncable_filename(filename: &str) -> bool {
    filename.ends_with(".md") || is_image_filename(filename)
}

/// A source the shell loads as-is rather than as a vault file. Mirrors
/// `isRemoteImageSource` in `src/features/images/vaultImageSrc.ts`.
pub fn is_remote_image_source(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://") || source.starts_with("data:")
}

/// A remote source a native shell may fetch for display: `http(s)` only.
/// `data:` is remote but is never fetched (#330).
pub fn is_http_image_source(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://")
}

/// A note's stored reference to a vault image: an image filename that is not a
/// remote source. This is what a picker/paste flow writes into source.
pub fn is_vault_image_reference(reference: &str) -> bool {
    !is_remote_image_source(reference) && is_image_filename(reference)
}

/// The vault-relative file (`/`-separated) a note's image reference names, or
/// `None` when it names no vault image. The one rule every shell resolves an
/// image reference with (desktop through `fs_image_path`, iOS and Android
/// through UniFFI):
///
/// - It is read from the vault root, never from the note's folder.
/// - It is percent-decoded as a URL path is: `%` followed by two ASCII hex
///   digits is one byte. A reference with any other `%`, or whose decoded bytes
///   are not UTF-8, is taken literally instead, so a file named `100%.png`
///   still loads.
/// - `.` and empty segments are dropped and `..` steps back one folder; a
///   reference that steps above the vault root names nothing.
/// - It names nothing when it is absolute, holds a `\` or a NUL, or is not an
///   image filename. A `:` is an ordinary character here (`12:30.png` is a
///   valid Unix name); Windows refuses it at its filesystem boundary
///   (`vault_fs`), where `C:` is a drive and `name:stream` a data stream.
///
/// Eligibility is decided by this answer at LOAD time, on every shell: a
/// destination the engine does not call remote is a vault image exactly when
/// this names a file (`photo%2Epng` is one). It is never run per keystroke.
pub fn vault_image_path(reference: &str) -> Option<String> {
    if is_remote_image_source(reference) {
        return None;
    }
    let decoded = percent_decode(reference).unwrap_or_else(|| reference.to_owned());
    if decoded.starts_with('/') || decoded.contains(['\\', '\0']) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    let path = parts.join("/");
    is_image_filename(&path).then_some(path)
}

/// The text with every `%XX` decoded, or `None` when a `%` is not followed by
/// two ASCII hex digits or the bytes are not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = hex_digit(*bytes.get(i + 1)?)?;
            let low = hex_digit(*bytes.get(i + 2)?)?;
            out.push(high << 4 | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|digit| digit as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared goldens every shell is held to (desktop's whole path in
    /// `image_commands`, the mobile entry point in `futo-notes-ffi`).
    #[test]
    fn a_vault_image_reference_names_the_file_the_shared_goldens_say() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/conformance/vault-image-references.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let reference = case["reference"].as_str().unwrap();
            assert_eq!(
                vault_image_path(reference).as_deref(),
                case["file"].as_str(),
                "{reference}"
            );
        }
    }

    #[test]
    fn classifies_notes_images_and_remote_sources() {
        assert!(is_syncable_filename("folder/note.md"));
        assert!(is_syncable_filename("image-123.png"));
        assert!(!is_syncable_filename("scan.tiff"));
        assert!(!is_syncable_filename("noextension"));
        assert!(is_vault_image_reference("pics/a b.JPG"));
        assert!(!is_vault_image_reference("https://x.test/a.png"));
        assert!(!is_vault_image_reference("note.md"));
        assert!(is_http_image_source("https://x.test/a.png"));
        assert!(is_http_image_source("http://x.test/a.png"));
        assert!(!is_http_image_source("data:image/png;base64,AAAA"));
        assert!(!is_http_image_source("HTTPS://x.test/a.png"));
        assert!(!is_http_image_source("a.png"));
    }
}
