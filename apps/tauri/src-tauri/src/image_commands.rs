//! Tauri commands for image import, clipboard paste, and showing a vault image.

use std::io::Read;
use std::path::{Path, PathBuf};

use futo_notes_core::files::{vault_fs, vault_mutation_guard};
use tauri::ipc::InvokeBody;
use tauri::AppHandle;

use crate::background_tasks::blocking;

// Canonical set lives in `futo_notes_core::image` (shared with the sync layer,
// the note domain, and the conformance-locked `@futo-notes/editor` hot path);
// no local copy to drift.
use futo_notes_core::image::IMAGE_EXTENSIONS;

fn validate_extension(extension: &str) -> Result<String, String> {
    if extension.len() > 10 {
        return Err("image extension too long".to_owned());
    }
    if extension.contains(['/', '\\', '\0']) || extension.contains("..") {
        return Err("image extension contains invalid characters".to_owned());
    }
    let extension = extension.to_lowercase();
    if !IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(format!("disallowed image extension: {extension}"));
    }
    Ok(extension)
}

/// Saved by the vault engine like a note, so a folder that refuses the write marks
/// the vault unusable (`vault_fs::access_refused`). The random part keeps two
/// devices that add an image in the same millisecond from syncing one name, and
/// `create_new` never replaces a file. It is atomic (tmp + install) and runs under
/// the process-wide vault guard, like every note write, so an exit landing inside
/// it (the close deadline, a crash) leaves no torn image and the deadline waits
/// for it (RC-89).
fn write_image(root: &Path, bytes: &[u8], extension: &str, now_ms: i64) -> Result<String, String> {
    let extension = validate_extension(extension)?;
    let suffix = hex::encode(rand::random::<[u8; 6]>());
    let filename = format!("image-{now_ms}-{suffix}.{extension}");
    let _vault_mutation = vault_mutation_guard()?;
    if vault_fs::create_new(root, &filename, bytes)? {
        Ok(filename)
    } else {
        Err(format!("image name already taken: {filename}"))
    }
}

/// Image bytes arrive as the raw IPC body, the way plugin-fs `writeFile` sends
/// them; the postMessage fallback delivers the same bytes as a JSON array.
fn image_bytes(body: &InvokeBody) -> Result<Vec<u8>, String> {
    match body {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        InvokeBody::Json(serde_json::Value::Array(values)) => values
            .iter()
            .map(|value| value.as_u64().and_then(|byte| u8::try_from(byte).ok()))
            .collect::<Option<Vec<u8>>>()
            .ok_or_else(|| "image bytes must each be 0-255".to_owned()),
        InvokeBody::Json(_) => Err("expected image bytes".to_owned()),
    }
}

/// Image bytes the webview holds — a drop, a pick, a pasted file.
#[tauri::command]
pub async fn fs_save_image(
    app: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    let extension = request
        .headers()
        .get("image-extension")
        .and_then(|value| value.to_str().ok())
        .ok_or("missing image extension")?
        .to_owned();
    let bytes = image_bytes(request.body())?;
    blocking(move || {
        write_image(
            &crate::vault_location::root(&app)?,
            &bytes,
            &extension,
            futo_notes_core::files::now_ms(),
        )
    })
    .await
}

#[tauri::command]
pub async fn fs_paste_clipboard_image(app: AppHandle) -> Result<String, String> {
    blocking(move || {
        use tauri_plugin_clipboard_manager::ClipboardExt;

        let image = app
            .clipboard()
            .read_image()
            .map_err(|error| format!("Clipboard read failed: {error}"))?;
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err("No image in clipboard".to_owned());
        }

        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|error| format!("PNG header error: {error}"))?;
            writer
                .write_image_data(image.rgba())
                .map_err(|error| format!("PNG write error: {error}"))?;
        }

        write_image(
            &crate::vault_location::root(&app)?,
            &bytes,
            "png",
            futo_notes_core::files::now_ms(),
        )
    })
    .await
}

/// Which vault image the webview means. A note's Markdown `Reference` (`my%20photo.png`)
/// names the file `futo_notes_image::vault_image_path` decodes it to; a `Path` is a file's
/// own vault-relative name as it is on disk (the Images view, an image just saved), taken
/// literally. Kept apart so `my%20photo.png` the file and `my%20photo.png` the reference
/// never stand for each other.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VaultImage {
    Reference(String),
    Path(String),
}

impl VaultImage {
    fn relative(&self) -> Result<String, String> {
        match self {
            Self::Reference(reference) => futo_notes_core::image::vault_image_path(reference),
            Self::Path(path) => {
                futo_notes_core::image::is_image_filename(path).then(|| path.clone())
            }
        }
        .ok_or_else(|| "not a vault image".to_owned())
    }
}

/// Where a checked vault-relative file is on disk, joined with this platform's separators:
/// a `/` joined onto a Windows `\\?\UNC\server\share` root would name no file.
fn on_disk(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_owned();
    path.extend(relative.split('/'));
    path
}

/// The image `image` names, opened as `vault_fs::open_regular_file` opens it — a regular
/// file inside the vault with no link on the way — and where it is on disk.
fn open_image(root: &Path, image: &VaultImage) -> Result<(PathBuf, std::fs::File), String> {
    let relative = image.relative()?;
    let file = vault_fs::open_regular_file(root, &relative)?;
    Ok((on_disk(root, &relative), file))
}

/// Where a vault image is on disk, for the asset protocol: answered only for one that
/// `fs_read_image` would also serve.
#[tauri::command]
pub async fn fs_image_path(app: AppHandle, image: VaultImage) -> Result<String, String> {
    blocking(move || {
        let (path, _) = open_image(&crate::vault_location::root(&app)?, &image)?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

/// A vault image's bytes, read from the handle that was checked, for a webview that cannot
/// load it through the asset protocol (a vault outside that protocol's scope).
#[tauri::command]
pub async fn fs_read_image(
    app: AppHandle,
    image: VaultImage,
) -> Result<tauri::ipc::Response, String> {
    blocking(move || {
        let (_, mut file) = open_image(&crate::vault_location::root(&app)?, &image)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| format!("read image: {error}"))?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
}

#[cfg(test)]
mod tests {
    //! Tests for image import and validation commands.
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir() -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "futo-tauri-media-{}-{}-{}",
            std::process::id(),
            futo_notes_core::files::now_ms(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn read_image(root: &Path, image: VaultImage) -> Result<Vec<u8>, String> {
        let (path, mut file) = open_image(root, &image)?;
        assert!(path.starts_with(root));
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        Ok(bytes)
    }

    fn reference(text: &str) -> VaultImage {
        VaultImage::Reference(text.to_owned())
    }

    fn literal(text: &str) -> VaultImage {
        VaultImage::Path(text.to_owned())
    }

    /// GH #65: a reference loads the file it decodes to; a file's own name loads that file,
    /// even when another file is named what the reference decodes to.
    #[test]
    fn a_reference_and_a_file_name_each_load_their_own_file() {
        let root = temp_dir();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("my photo.png"), b"spaced").unwrap();
        fs::write(root.join("my%20photo.png"), b"percent").unwrap();
        fs::write(root.join("sub/img.png"), b"sub").unwrap();

        assert_eq!(
            read_image(&root, reference("my%20photo.png")).unwrap(),
            b"spaced"
        );
        assert_eq!(
            read_image(&root, literal("my%20photo.png")).unwrap(),
            b"percent"
        );
        assert_eq!(
            read_image(&root, literal("my photo.png")).unwrap(),
            b"spaced"
        );
        assert_eq!(
            read_image(&root, reference("./sub/../sub/img.png")).unwrap(),
            b"sub"
        );
        assert!(read_image(&root, reference("../my photo.png")).is_err());
        assert!(read_image(&root, literal("./sub/img.png")).is_err());
        assert!(read_image(&root, literal("../my photo.png")).is_err());
        assert!(read_image(&root, literal("sub")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    /// GH #65, the shared goldens over desktop's whole path: the engine projects the note's
    /// Markdown, and the destination it hands the webview loads exactly the golden file
    /// (`fs_read_image`'s open), or nothing, from a real vault holding every golden file.
    #[test]
    fn a_note_image_loads_the_file_the_shared_goldens_say() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/conformance/vault-image-references.json"
        ))
        .unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        let on_this_platform =
            |case: &serde_json::Value| !cfg!(windows) || case["windows"].as_bool() != Some(false);
        let root = temp_dir();
        // macOS and Windows volumes are case-insensitive by default, so goldens whose files
        // differ only in case (`Café.jpg`, `café.jpg`) are one file there; their load is
        // only asserted on a case-sensitive volume.
        fs::write(root.join("case-probe"), b"").unwrap();
        let case_insensitive = root.join("CASE-PROBE").exists();
        fs::remove_file(root.join("case-probe")).unwrap();
        let spellings: std::collections::BTreeSet<&str> = cases
            .iter()
            .filter_map(|case| case["file"].as_str())
            .collect();
        let shares_a_file_by_case = |case: &serde_json::Value| {
            case_insensitive
                && case["file"].as_str().is_some_and(|file| {
                    let file = file.to_lowercase();
                    spellings
                        .iter()
                        .filter(|other| other.to_lowercase() == file)
                        .count()
                        > 1
                })
        };
        for case in cases.iter().filter(|case| on_this_platform(case)) {
            if shares_a_file_by_case(case) {
                continue;
            }
            if let Some(file) = case["file"].as_str() {
                let path = on_disk(&root, file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, file.as_bytes()).unwrap();
            }
        }
        for case in cases {
            let markdown = case["markdown"].as_str().unwrap();
            let session = futo_notes_editor::EditorSession::open(markdown);
            let whole = futo_notes_editor::DisplayRange {
                start: futo_notes_editor::DisplayOffset(0),
                end: futo_notes_editor::DisplayOffset(session.display_len()),
            };
            let projected = session.project(session.revision(), whole).unwrap();
            let image = projected.atoms.first().and_then(|atom| atom.image.as_ref());
            let image = image.unwrap_or_else(|| panic!("no image projected from {markdown}"));
            assert_eq!(
                image.destination,
                case["reference"].as_str().unwrap(),
                "{markdown}"
            );
            if shares_a_file_by_case(case) {
                continue;
            }
            let loaded = read_image(&root, reference(&image.destination)).ok();
            let expected = case["file"]
                .as_str()
                .filter(|_| on_this_platform(case))
                .map(|file| file.as_bytes().to_vec());
            assert_eq!(loaded, expected, "{markdown}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// An image-named link must not hand out what it points at.
    #[cfg(unix)]
    #[test]
    fn an_image_named_link_out_of_the_vault_is_refused() {
        let root = temp_dir();
        let outside = temp_dir();
        fs::write(outside.join("secret.txt"), b"secret").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("evil.png")).unwrap();
        assert!(read_image(&root, reference("evil.png")).is_err());
        assert!(read_image(&root, literal("evil.png")).is_err());
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    /// GH #65: a vault on a network share. `\\?\UNC\` turns off Windows path
    /// normalization, so a `/` joined onto it would name no file.
    #[cfg(windows)]
    #[test]
    fn an_image_on_a_network_share_vault_gets_a_native_path() {
        for root in [r"\\server\share\notes", r"\\?\UNC\server\share\notes"] {
            assert_eq!(
                on_disk(Path::new(root), "sub/my photo.png"),
                PathBuf::from(format!(r"{root}\sub\my photo.png"))
            );
        }
    }

    #[test]
    fn extension_allowlist_is_case_insensitive_and_traversal_safe() {
        assert_eq!(validate_extension("Png").unwrap(), "png");
        assert!(validate_extension("../png").is_err());
        assert!(validate_extension("bad\0png").is_err());
        assert!(validate_extension("abcdefghijklmnop").is_err());
        assert!(validate_extension("exe").is_err());
    }

    #[test]
    fn image_write_returns_a_vault_relative_filename() {
        let root = temp_dir();
        let filename = write_image(&root, b"image", "PNG", 42).unwrap();
        assert!(filename.starts_with("image-42-") && filename.ends_with(".png"));
        assert_eq!(fs::read(root.join(filename)).unwrap(), b"image");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn images_saved_in_the_same_millisecond_get_different_names() {
        let root = temp_dir();
        let first = write_image(&root, b"first", "png", 42).unwrap();
        let second = write_image(&root, b"second", "png", 42).unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read(root.join(first)).unwrap(), b"first");
        assert_eq!(fs::read(root.join(second)).unwrap(), b"second");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_bytes_arrive_raw_or_as_a_json_array_of_bytes() {
        assert_eq!(image_bytes(&InvokeBody::Raw(vec![1, 2])).unwrap(), [1, 2]);
        let array = InvokeBody::Json(serde_json::json!([0, 255]));
        assert_eq!(image_bytes(&array).unwrap(), [0, 255]);
        assert!(image_bytes(&InvokeBody::Json(serde_json::json!([256]))).is_err());
        assert!(image_bytes(&InvokeBody::Json(serde_json::json!(["1"]))).is_err());
        assert!(image_bytes(&InvokeBody::Json(serde_json::json!({ "bytes": [1] }))).is_err());
    }

    /// RC-89: an image lands whole (no torn file, no temp left) and only while the
    /// process-wide vault guard is free, so the close deadline waits for it.
    #[test]
    fn image_write_is_atomic_and_waits_for_the_vault_guard() {
        let root = temp_dir();
        let held = vault_mutation_guard().unwrap();
        let writer_root = root.clone();
        let writer =
            std::thread::spawn(move || write_image(&writer_root, b"image", "png", 42).unwrap());
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(
            !writer.is_finished(),
            "the write must wait for the vault guard"
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        drop(held);
        let filename = writer.join().unwrap();
        let names: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![filename]);
        fs::remove_dir_all(root).unwrap();
    }
}
