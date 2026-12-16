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

/// Where a pulled note's name lands on this disk. A case-insensitive disk
/// answers `ios-Plans/note.md` with the file in a directory it holds as
/// `ios-plans`, so the note is filed under the directory's spelling: the
/// checkpoint then names the file as the disk lists it, and the next push does
/// not read the mismatch as a rename back to the old spelling (undoing the
/// peer's). The folder's own record respells the directory
/// (`apply_removals`), and that respell takes the notes' names along. A disk
/// that tells the two spellings apart (Linux) keeps them as two folders.
pub(in crate::sync) fn filed_under_disk_directory(root: &Path, name: &str) -> String {
    let Some((directory, leaf)) = name.rsplit_once('/') else {
        return name.to_owned();
    };
    match disk_folder_for(root, directory) {
        Ok(spelled) => format!("{spelled}/{leaf}"),
        Err(_) => name.to_owned(),
    }
}

/// The path `folder` takes on this disk: each directory along it that the disk
/// already holds under another spelling it cannot store beside it keeps that
/// spelling; the rest is `folder` as named. On a disk that tells the spellings
/// apart (Linux, an iOS device) this is `folder` itself, and a peer's
/// `plans` becomes a second folder beside `Plans`.
pub(super) fn disk_folder_for(root: &Path, folder: &str) -> Result<String, String> {
    vault_fs::validate_path(root, folder)?;
    let mut spelled: Vec<String> = Vec::new();
    let mut components = folder.split('/');
    for component in components.by_ref() {
        let parent = spelled.join("/");
        let mut equivalent = None;
        let wanted = collision_key(component);
        let entries = match std::fs::read_dir(root.join(&parent)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                spelled.push(component.to_owned());
                break;
            }
            Err(error) => return Err(error.to_string()),
        };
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
                equivalent = Some(name);
                break;
            }
            if equivalent.is_none() && collision_key(&name) == wanted {
                equivalent = Some(name);
            }
        }
        let wanted_path = if parent.is_empty() {
            component.to_owned()
        } else {
            format!("{parent}/{component}")
        };
        match equivalent {
            Some(name)
                if name == component
                    || is_local_folder(root, &wanted_path)?
                    || folds_names(root, &parent) =>
            {
                spelled.push(name)
            }
            _ => {
                spelled.push(component.to_owned());
                break;
            }
        }
    }
    spelled.extend(components.map(str::to_owned));
    Ok(spelled.join("/"))
}

const FOLD_PROBE_PREFIX: &str = ".sf-fold-";

/// Whether directory `parent` stores two names that differ only in case as
/// one, asked by creating a hidden pair of them. A lookup cannot answer it
/// everywhere: an iOS Simulator process looks names up case-sensitively on the
/// Mac's case-insensitive volume, which still refuses the second spelling, so
/// there `Plans` and `plans` are one directory that a lookup of the other
/// spelling does not find.
fn folds_names(root: &Path, parent: &str) -> bool {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = |case: &str| {
        let probe = format!(
            "{FOLD_PROBE_PREFIX}{}-{sequence}-{case}",
            std::process::id()
        );
        if parent.is_empty() {
            probe
        } else {
            format!("{parent}/{probe}")
        }
    };
    let (lower, upper) = (name("a"), name("A"));
    if vault_fs::create_dir(root, &lower).is_err() {
        return false;
    }
    let folds = match vault_fs::create_dir(root, &upper) {
        Ok(()) => {
            let _ = vault_fs::remove_dir(root, &upper, false);
            false
        }
        Err(_) => !exact_folder_exists(root, &upper).unwrap_or(true),
    };
    let _ = vault_fs::remove_dir(root, &lower, false);
    folds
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

/// Names a respell's hop: a hidden directory beside the vault root that holds
/// the folder between its two renames, and the sidecar that says where it
/// belongs. Hidden names are invisible to the sync scan, so a hop nobody
/// restores reads as a deleted folder and every note in it as a local delete.
const HOP_PREFIX: &str = ".sf-fhop-";
const HOP_SIDECAR_SUFFIX: &str = ".path";

pub(super) fn hop_names(from: &str, to: &str) -> (String, String) {
    let digest = futo_notes_core::hash::hash_sha256(&format!("{from}\0{to}"));
    let hop = format!("{HOP_PREFIX}{digest}");
    let sidecar = format!("{hop}{HOP_SIDECAR_SUFFIX}");
    (hop, sidecar)
}

#[cfg(test)]
thread_local! {
    /// Test seam: stop a respell right after its first rename, the way a
    /// process death would, leaving the hop and its sidecar behind.
    pub(super) static CRASH_AFTER_HOP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Put the folder held in `hop` back under a spelling nothing else holds:
/// where it came from, else where it was going, else a visible name of its
/// own, so its notes are never left hidden. Removes the sidecar once it has
/// landed. Caller holds the vault guard.
fn restore_hop(
    root: &Path,
    hop: &str,
    sidecar: &str,
    from: &str,
    to: &str,
    pre_write: &PreWrite,
) -> Result<(), String> {
    let stranded = format!("{from} (interrupted rename)");
    for candidate in [from, to, stranded.as_str()] {
        if vault_fs::exists(root, candidate)? {
            continue;
        }
        pre_write(candidate);
        if vault_fs::rename(root, hop, candidate)? {
            vault_fs::remove(root, sidecar)?;
            return Ok(());
        }
    }
    Err(format!("no free name to restore the folder held in {hop}"))
}

/// Restore every folder a crashed respell left in a hop, before the scan can
/// read it as deleted. The folder goes back to the spelling the checkpoint
/// still records (a respell updates the checkpoint only after both renames),
/// and the pull applies the rename again. Run at the start of a push and of a
/// pull, beside the tombstone claims' recovery. Err names a hop that is still
/// in place (a read-only vault, no free name): the caller must not scan, or
/// its notes read as deleted and the push tombstones them.
pub(in crate::sync) fn recover_interrupted_respells(
    root: &Path,
    pre_write: &PreWrite,
) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(());
    };
    let sidecars: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(HOP_PREFIX) && name.ends_with(HOP_SIDECAR_SUFFIX))
        .collect();
    let mut unrecovered = None;
    for sidecar in sidecars {
        let _vault_mutation = vault_mutation_guard()?;
        let hop = sidecar.trim_end_matches(HOP_SIDECAR_SUFFIX);
        let recovered = match vault_fs::exists(root, hop) {
            // The crash came before the first rename or after the second.
            Ok(false) => {
                let _ = vault_fs::remove(root, &sidecar);
                Ok(())
            }
            Ok(true) => {
                let intent = vault_fs::read(root, &sidecar)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<(String, String)>(&bytes).ok());
                match intent {
                    Some((from, to)) => restore_hop(root, hop, &sidecar, &from, &to, pre_write),
                    None => Err(format!("cannot read where the folder in {hop} came from")),
                }
            }
            Err(error) => Err(error),
        };
        if let Err(error) = recovered {
            unrecovered.get_or_insert(error);
        }
    }
    unrecovered.map_or(Ok(()), Err)
}

/// Rename `from` to `to`, which differ only in case. The folder passes through
/// a hop between the two renames, because a case-insensitive disk answers
/// `to` with `from` until `from` has moved. The intent is written first and
/// restored from on the next sync, so a crash between the renames leaves the
/// folder under its old spelling, not hidden.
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
    let (hop, sidecar) = hop_names(from, to);
    if vault_fs::exists(root, &hop)? {
        return Err(format!("an earlier rename of {from} is still unrecovered"));
    }
    let intent = serde_json::to_vec(&(from, to)).map_err(|error| error.to_string())?;
    vault_fs::write_atomic(root, &sidecar, &intent)?;
    pre_write(from);
    pre_write(to);
    // An error here may still have moved the folder: the sidecar stays, and
    // the next sync restores or discards it.
    if !vault_fs::rename(root, from, &hop)? {
        let _ = vault_fs::remove(root, &sidecar);
        return Ok(false);
    }
    #[cfg(test)]
    if CRASH_AFTER_HOP.with(|crash| crash.replace(false)) {
        return Err("simulated crash between the renames".into());
    }
    let landed = if vault_fs::exists(root, to)? {
        Ok(false)
    } else {
        vault_fs::rename(root, &hop, to)
    };
    match landed {
        Ok(true) => {
            let _ = vault_fs::remove(root, &sidecar);
            Ok(true)
        }
        other => {
            restore_hop(root, &hop, &sidecar, from, to, pre_write)?;
            Err(other
                .err()
                .unwrap_or_else(|| format!("{to} appeared during the rename of {from}")))
        }
    }
}
