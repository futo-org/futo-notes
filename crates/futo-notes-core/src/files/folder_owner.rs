//! Which kind of FUTO Notes build a notes folder belongs to, so a development
//! build never opens a production install's folder.
//!
//! Separate apps cannot read each other's preferences, so the folder itself
//! carries the mark: a hidden file in its root, [`OWNER_MARKER_FILE`], holding
//! the identifier (Android applicationId, Tauri identifier) of the build that
//! first opened it. Every build writes it when it opens a folder; a development
//! build refuses a folder, or one around or inside it at any depth, whose mark
//! names a production install. A production build is never refused: the rule
//! protects real notes from a dev build, and a production install locked out of
//! its own user's folder protects nothing. The note scan, the note list and
//! sync all skip dotfiles, so the mark is never a note and never uploaded. The
//! rule is pinned for every platform by `tests/conformance/folder-owner.json`;
//! Kotlin (`FolderOwner`) mirrors it. iOS has no folder choice (its sandbox is
//! per bundle), so it has no copy.
//!
//! A folder with no mark is the user's own unless a development build would open
//! it, or sit around or inside one, with sync state in it ([`has_sync_state`]):
//! that is what a production folder from before this rule looks like, so the dev
//! build declines it. The dev build's own default folder is exempt (it never
//! carried a mark before), as is anything inside `FUTO_NOTES_DATA_DIR`.
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use super::app_files::{LEGACY_SYNC_STATE_FILE, SYNC_ANCESTRY_FILE, SYNC_STATE_FILE};

/// The hidden file, in a notes folder's root, naming the build that owns it.
pub const OWNER_MARKER_FILE: &str = ".futo-notes-owner";

/// The most subfolders [`check_folder`] reads below a folder before a development
/// build gives up and declines it: the picker asks per row and every desktop
/// command asks per call, so the walk stays bounded. A notes folder is nowhere
/// near this; a folder holding a whole projects tree is.
pub const MAX_DESCENDANT_FOLDERS: usize = 1000;

/// Why a development build must not open a folder. A production build is never
/// refused: the rule protects real notes from a dev build, and a production
/// install declining its own user's folder would protect nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerRefusal {
    /// The mark (or one on the way: an ancestor, a subfolder at any depth)
    /// names a production install.
    ProductionFolder,
    /// No mark, but sync state: possibly a production folder from a build that
    /// did not mark folders. Also read in ancestors and in subfolders.
    UnmarkedSyncedFolder,
    /// More than [`MAX_DESCENDANT_FOLDERS`] subfolders: not provably free of
    /// a production folder.
    TreeTooLarge,
    /// The mark is a symbolic link, or not a regular file, or cannot be read:
    /// it cannot be trusted, and writing through it could reach any file.
    UnsafeMarker,
}

impl OwnerRefusal {
    /// Why, as the clause a refusal message ends on ("... : <reason>"), for the
    /// shells that word the refusal themselves.
    pub fn reason(self) -> &'static str {
        match self {
            Self::ProductionFolder => "a production install of FUTO Notes uses it",
            Self::UnmarkedSyncedFolder => {
                "it holds sync state that may belong to a production install"
            }
            Self::TreeTooLarge => {
                "it holds too many folders to check that none belongs to a production install"
            }
            Self::UnsafeMarker => "its owner mark is a link, so it cannot be trusted",
        }
    }
}

/// Dev installs are the `.dev` identifiers (`com.futo.notes.dev`,
/// `com.futo.notes.perf.dev`), the same split the data folders follow.
pub fn is_dev_identifier(identifier: &str) -> bool {
    identifier.ends_with(".dev")
}

/// The identifier a mark's text names: its first non-blank line, trimmed.
pub fn parse_marker(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

/// THE rule. `marker` is the mark's text, `None` when absent;
/// `has_sync_state` and `is_own_default` only matter without a mark.
/// A production build is never refused.
pub fn decide(
    own_identifier: &str,
    marker: Option<&str>,
    has_sync_state: bool,
    is_own_default: bool,
) -> Result<(), OwnerRefusal> {
    if !is_dev_identifier(own_identifier) {
        return Ok(());
    }
    match marker.and_then(parse_marker) {
        Some(owner) if is_dev_identifier(owner) => Ok(()),
        Some(_) => Err(OwnerRefusal::ProductionFolder),
        None if has_sync_state && !is_own_default => Err(OwnerRefusal::UnmarkedSyncedFolder),
        None => Ok(()),
    }
}

/// Whether sync has ever written its state into `folder`.
pub fn has_sync_state(folder: &Path) -> bool {
    [SYNC_STATE_FILE, LEGACY_SYNC_STATE_FILE, SYNC_ANCESTRY_FILE]
        .iter()
        .any(|name| folder.join(name).is_file())
}

/// What a folder's mark file is. Looked at without following a link.
enum Marker {
    Absent,
    Text(String),
    Unsafe,
}

fn read_marker(folder: &Path) -> Marker {
    let path = folder.join(OWNER_MARKER_FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Marker::Absent,
        Ok(meta) if meta.file_type().is_file() => {
            fs::read_to_string(&path).map_or(Marker::Unsafe, Marker::Text)
        }
        _ => Marker::Unsafe,
    }
}

/// [`decide`] on what `folder` holds, with a mark that cannot be trusted refused.
fn decide_folder(
    own_identifier: &str,
    folder: &Path,
    is_own_default: bool,
) -> Result<(), OwnerRefusal> {
    match read_marker(folder) {
        Marker::Unsafe => Err(OwnerRefusal::UnsafeMarker),
        Marker::Text(text) => decide(own_identifier, Some(&text), false, is_own_default),
        Marker::Absent => decide(own_identifier, None, has_sync_state(folder), is_own_default),
    }
}

/// Whether a development build may open `folder`, by the marks on it and on
/// every folder the note walk, sync and a Full reset can reach from it: its
/// ancestors (a folder inside another build's folder is walked and uploaded by
/// that build) and ALL its subfolders (a folder holding another build's folder
/// walks it). `folder` is resolved first, so a path through a symlinked
/// ancestor is judged where it really is; the walk never follows a symlinked
/// subfolder and skips dot-folders, which no walk of notes enters. A production
/// build is never refused, so none of this runs for it.
pub fn check_folder(
    own_identifier: &str,
    folder: &Path,
    is_own_default: bool,
) -> Result<(), OwnerRefusal> {
    if !is_dev_identifier(own_identifier) {
        return Ok(());
    }
    let folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    decide_folder(own_identifier, &folder, is_own_default)?;
    for ancestor in folder.ancestors().skip(1) {
        decide_folder(own_identifier, ancestor, false)?;
    }
    let mut pending = vec![folder];
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || entry.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            visited += 1;
            if visited > MAX_DESCENDANT_FOLDERS {
                return Err(OwnerRefusal::TreeTooLarge);
            }
            let path = entry.path();
            decide_folder(own_identifier, &path, false)?;
            pending.push(path);
        }
    }
    Ok(())
}

/// Marks `folder` as this build's once it is open. Never creates the folder:
/// a chosen folder that vanished stays vanished.
///
/// A mark naming the other kind of build is never overwritten, and a mark that
/// is a link or not a regular file is never written through. A development
/// build gets those back as the refusal (open nothing); a production build, which
/// is never refused, simply leaves the mark as it found it. The first mark is
/// created exclusively (`create_new`, which does not follow a link), so two
/// builds opening an unmarked folder at once cannot both write. A mark of this
/// kind is left alone, whatever its exact text, so reopening touches nothing.
pub fn claim_folder(own_identifier: &str, folder: &Path) -> Result<(), ClaimError> {
    if !folder.is_dir() {
        return Ok(());
    }
    let own_is_dev = is_dev_identifier(own_identifier);
    let declined = |refusal| {
        if own_is_dev {
            Err(ClaimError::Refused(refusal))
        } else {
            Ok(())
        }
    };
    let marker = folder.join(OWNER_MARKER_FILE);
    let text = format!("{own_identifier}\n");
    for attempt in 0..CLAIM_ATTEMPTS {
        match read_marker(folder) {
            Marker::Unsafe => return declined(OwnerRefusal::UnsafeMarker),
            Marker::Text(current) => match parse_marker(&current) {
                Some(owner) if is_dev_identifier(owner) == own_is_dev => return Ok(()),
                Some(_) => return declined(OwnerRefusal::ProductionFolder),
                // Blank: another build between creating the mark and writing it,
                // so look again before it is taken for nothing.
                None if attempt + 1 < CLAIM_ATTEMPTS => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                None => return fs::write(&marker, text).map_err(ClaimError::Io),
            },
            Marker::Absent => {
                match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&marker)
                {
                    Ok(mut file) => return file.write_all(text.as_bytes()).map_err(ClaimError::Io),
                    // Lost the race: read what the winner wrote.
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(ClaimError::Io(error)),
                }
            }
        }
    }
    Ok(())
}

const CLAIM_ATTEMPTS: usize = 4;

/// Why [`claim_folder`] did not leave this build's mark.
#[derive(Debug)]
pub enum ClaimError {
    /// A development build found another kind of mark, or an unsafe one: do not
    /// open the folder.
    Refused(OwnerRefusal),
    /// The mark could not be written. Best effort: the folder is still the
    /// user's.
    Io(std::io::Error),
}

#[cfg(test)]
mod tests;
