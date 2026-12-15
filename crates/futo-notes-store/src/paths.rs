use std::collections::HashSet;
use std::path::{Path, PathBuf};

use futo_notes_core::files::{collision_key, ensure_safe_note_id, safe_note_path};

pub(crate) fn same_note_parent(left: &str, right: &str) -> bool {
    collision_key(&futo_notes_model::split_id(left).0)
        == collision_key(&futo_notes_model::split_id(right).0)
}

pub(crate) fn unique_note_id(
    root: &Path,
    wanted: &str,
    exclude: Option<&str>,
) -> Result<String, String> {
    ensure_safe_note_id(wanted)?;
    // `unique_against` only ever asks about `wanted` and its `-<n>` suffixes,
    // which all fold to the same folder prefix, so the candidates in those
    // folders are the whole occupied set that can matter.
    let occupied = crate::vault::collision_candidates(root, wanted)
        .into_iter()
        .filter(|id| Some(id.as_str()) != exclude)
        .collect::<HashSet<_>>();
    Ok(unique_against(wanted, &occupied))
}

pub(crate) fn unique_folder_path(
    root: &Path,
    wanted: &str,
    exclude: Option<&str>,
) -> Result<String, String> {
    folder_path(root, wanted)?;
    let occupied = crate::vault::folders(root)
        .into_iter()
        .filter(|path| Some(path.as_str()) != exclude)
        .collect::<HashSet<_>>();
    Ok(unique_against(wanted, &occupied))
}

pub(crate) fn unique_against(wanted: &str, occupied: &HashSet<String>) -> String {
    let keys: HashSet<String> = occupied.iter().map(|id| collision_key(id)).collect();
    first_free_variant(wanted, |candidate| {
        !keys.contains(&collision_key(candidate))
    })
}

pub(crate) fn first_free_variant(wanted: &str, is_free: impl Fn(&str) -> bool) -> String {
    if is_free(wanted) {
        return wanted.to_owned();
    }
    for suffix in 2u64.. {
        let candidate = format!("{wanted}-{suffix}");
        if is_free(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// Whether `candidate` is `wanted` itself or one of the numeric collision
/// suffixes `first_free_variant` mints (`<wanted>-2`, `<wanted>-3`, ...). Kept
/// beside it so the `-<n>` suffix format lives in one place — used
/// to recognize a note a park of `wanted` could have produced WITHOUT matching a
/// merely similarly-named note ("<wanted> draft"), which `starts_with` did.
pub(crate) fn is_unique_variant(wanted: &str, candidate: &str) -> bool {
    candidate == wanted
        || candidate
            .strip_prefix(wanted)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn folder_path(root: &Path, folder: &str) -> Result<PathBuf, String> {
    if folder.is_empty()
        || folder.contains('\\')
        || folder.starts_with('/')
        || folder.ends_with('/')
    {
        return Err("invalid folder path".to_owned());
    }
    let components = folder.split('/').collect::<Vec<_>>();
    if components.len() > futo_notes_core::files::MAX_FOLDER_DEPTH
        || components
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
        || !futo_notes_model::validate_folder_path(folder).is_empty()
    {
        return Err("invalid folder path".to_owned());
    }
    let mut path = root.to_owned();
    for component in components {
        path.push(component);
    }
    futo_notes_core::files::vault_fs::validate_path(root, folder)?;
    Ok(path)
}

/// The folder a note goes into: the vault root (`""`) or a valid folder path,
/// so a typed `.Drafts` fails instead of hiding the note from the listing.
pub(crate) fn validate_note_folder(root: &Path, folder: &str) -> Result<(), String> {
    if folder.is_empty() {
        return Ok(());
    }
    folder_path(root, folder).map(|_| ())
}

pub(crate) fn note_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    let path = safe_note_path(root, id)?;
    futo_notes_core::files::vault_fs::validate_path(root, &format!("{id}.md"))?;
    Ok(path)
}
