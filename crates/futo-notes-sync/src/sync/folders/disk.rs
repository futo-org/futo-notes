//! What a folder is on this disk: its spelling, its junk, and removing it.

use super::*;

/// Files an OS or file manager drops into a folder on its own. They never
/// sync, and a folder holding only these is empty as far as a user can tell,
/// so a peer's folder delete removes them along with the folder.
pub(super) fn is_junk(name: &str) -> bool {
    name.starts_with("._")
        || [
            ".DS_Store",
            ".directory",
            "Thumbs.db",
            "ehthumbs.db",
            "desktop.ini",
        ]
        .iter()
        .any(|junk| name.eq_ignore_ascii_case(junk))
}

/// Whether `folder` is a directory in the vault (never through a symlink).
pub(super) fn is_local_folder(root: &Path, folder: &str) -> Result<bool, String> {
    vault_fs::validate_path(root, folder)?;
    match std::fs::symlink_metadata(root.join(folder)) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether a directory spelled exactly `folder` — same case — is in the vault.
/// A case-insensitive filesystem answers a lookup of `Proj` with `proj`, so a
/// lookup cannot tell a case-only rename from no change; the listing can.
pub(super) fn exact_folder_exists(root: &Path, folder: &str) -> Result<bool, String> {
    vault_fs::validate_path(root, folder)?;
    let mut directory = root.to_owned();
    for component in folder.split('/') {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.to_string()),
        };
        let mut found = false;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_name() == component {
                found = entry
                    .file_type()
                    .map_err(|error| error.to_string())?
                    .is_dir();
                break;
            }
        }
        if !found {
            return Ok(false);
        }
        directory.push(component);
    }
    Ok(true)
}

/// The directory this disk holds for `folder`: its exact spelling when that
/// exists, else one whose components differ only in case or Unicode
/// normalization (what a case-insensitive filesystem resolves the name to).
pub(super) fn on_disk_spelling(root: &Path, folder: &str) -> Result<Option<String>, String> {
    vault_fs::validate_path(root, folder)?;
    let mut directory = root.to_owned();
    let mut spelled = Vec::new();
    for component in folder.split('/') {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let wanted = collision_key(component);
        let mut equivalent = None;
        let mut exact = false;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_dir()
            {
                continue;
            }
            if name == component {
                exact = true;
                break;
            }
            if equivalent.is_none() && collision_key(&name) == wanted {
                equivalent = Some(name);
            }
        }
        let Some(name) = (if exact {
            Some(component.to_owned())
        } else {
            equivalent
        }) else {
            return Ok(None);
        };
        directory.push(&name);
        spelled.push(name);
    }
    Ok(Some(spelled.join("/")))
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::sync) enum RemoveOutcome {
    Removed,
    Absent,
    Kept,
}

/// Remove `folder` when it holds nothing but junk, under the vault guard so a
/// note saved into it cannot land between the check and the removal.
pub(in crate::sync) fn remove_if_only_junk(
    root: &Path,
    folder: &str,
    pre_write: &PreWrite,
) -> Result<RemoveOutcome, String> {
    let _vault_mutation = vault_mutation_guard()?;
    if !exact_folder_exists(root, folder)? {
        return Ok(if vault_fs::exists(root, folder)? {
            RemoveOutcome::Kept
        } else {
            RemoveOutcome::Absent
        });
    }
    let mut junk = Vec::new();
    for entry in std::fs::read_dir(root.join(folder)).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Ok(RemoveOutcome::Kept);
        };
        if !kind.is_file() || !is_junk(&name) {
            return Ok(RemoveOutcome::Kept);
        }
        junk.push(name);
    }
    for name in junk {
        let relative = format!("{folder}/{name}");
        pre_write(&relative);
        vault_fs::remove(root, &relative)?;
    }
    pre_write(folder);
    vault_fs::remove_dir(root, folder, false)?;
    Ok(RemoveOutcome::Removed)
}

pub(super) fn respell(
    root: &Path,
    from: &str,
    to: &str,
    pre_write: &PreWrite,
) -> Result<bool, String> {
    let _vault_mutation = vault_mutation_guard()?;
    if !exact_folder_exists(root, from)? || exact_folder_exists(root, to)? {
        return Ok(false);
    }
    pre_write(from);
    pre_write(to);
    vault_fs::rename_case(root, from, to)?;
    Ok(true)
}
