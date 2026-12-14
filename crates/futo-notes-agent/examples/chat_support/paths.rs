//! M3 for the Mac runner: nothing it reads or writes is in the real vault.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Refuses a canonical `path` equal to, inside or above the real vault, or with a
/// component named futo-notes.
fn refuse_vault(path: &Path) -> Result<(), String> {
    let folded = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let path_folded = folded(path);
    if let Some(home) = std::env::var_os("HOME") {
        let vault = Path::new(&home).join("Documents").join("futo-notes");
        if let Ok(vault) = vault.canonicalize() {
            let vault = folded(&vault);
            if path_folded.starts_with(&vault) || vault.starts_with(&path_folded) {
                return Err("refusing the real vault (equal, inside or above it)".to_owned());
            }
        }
    }
    let named_vault = path.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        name.trim_end_matches(['.', ' ']).to_lowercase() == "futo-notes"
    });
    if named_vault {
        return Err("refusing a path with a component named futo-notes".to_owned());
    }
    Ok(())
}

/// The canonical notes path, refused if it is the real vault.
pub fn checked_notes_dir(notes: &Path) -> Result<PathBuf, String> {
    let notes = notes
        .canonicalize()
        .map_err(|error| format!("--notes {}: {error}", notes.display()))?;
    refuse_vault(&notes)?;
    Ok(notes)
}

/// A conversation file to read or write: a `.json` in an existing folder outside the
/// real vault, and not a symlink. Returns its path under the canonical folder.
pub fn checked_conversation_file(path: &Path) -> Result<PathBuf, String> {
    let shown = path.display();
    if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
        return Err(format!("{shown}: a conversation file ends in .json"));
    }
    let name = path
        .file_name()
        .ok_or_else(|| format!("{shown}: no file name"))?;
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("{shown}: {error}"))?;
    let file = parent.join(name);
    refuse_vault(&file).map_err(|reason| format!("{shown}: {reason}"))?;
    if fs::symlink_metadata(&file).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("{shown}: refusing a symlink"));
    }
    Ok(file)
}

/// Writes `text` to a temporary file beside `path`, syncs it, then renames it over
/// `path`: a failed save leaves the old file whole.
pub fn save_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let written = fs::File::create(&temp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    if let Err(error) = written.and_then(|()| fs::rename(&temp, path)) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_file_must_be_json_outside_any_futo_notes_folder() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("futo-notes");
        fs::create_dir(&vault).unwrap();
        assert!(checked_conversation_file(&vault.join("Plan.json")).is_err());
        assert!(checked_conversation_file(&dir.path().join("Plan.md")).is_err());
        assert!(checked_conversation_file(&dir.path().join("missing/chat.json")).is_err());
        let ok = checked_conversation_file(&dir.path().join("chat.json")).unwrap();
        assert_eq!(ok.file_name().unwrap(), "chat.json");

        #[cfg(unix)]
        {
            let link = dir.path().join("link.json");
            std::os::unix::fs::symlink(vault.join("note.md"), &link).unwrap();
            assert!(checked_conversation_file(&link).is_err());
        }
    }

    #[test]
    fn saving_replaces_the_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat.json");
        fs::write(&file, "old").unwrap();
        save_atomically(&file, "{\"new\":true}").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "{\"new\":true}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
