//! Which kind of FUTO Notes build a notes folder belongs to, so a development
//! build and a production install never open each other's folders.
//!
//! Separate apps cannot read each other's preferences, so the folder itself
//! carries the mark: a hidden file in its root, [`OWNER_MARKER_FILE`], holding
//! the identifier (Android applicationId, Tauri identifier) of the build that
//! last opened it. Every build writes it when it opens a folder, and refuses a
//! folder whose mark names the other kind of build. The note scan, the note
//! list and sync all skip dotfiles, so the mark is never a note and never
//! uploaded. The rule is pinned for every platform by
//! `tests/conformance/folder-owner.json`; Kotlin (`NotesStorage`) mirrors it.
//! iOS has no folder choice (its sandbox is per bundle), so it has no copy.
//!
//! A folder with no mark is the user's own unless a development build would
//! open it with sync state in it ([`has_sync_state`]): that is what a production
//! folder from before this rule looks like, so the dev build declines it. The
//! dev build's own default folder is exempt (it never carried a mark before),
//! as is anything inside `FUTO_NOTES_DATA_DIR`.
use std::fs;
use std::path::Path;

use super::app_files::{LEGACY_SYNC_STATE_FILE, SYNC_ANCESTRY_FILE, SYNC_STATE_FILE};

/// The hidden file, in a notes folder's root, naming the build that owns it.
pub const OWNER_MARKER_FILE: &str = ".futo-notes-owner";

/// Why a build must not open a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerRefusal {
    /// A development build, and the mark names a production install.
    ProductionFolder,
    /// A production build, and the mark names a development build.
    DevFolder,
    /// A development build, no mark, but sync state: possibly a production
    /// folder from a build that did not mark folders.
    UnmarkedSyncedFolder,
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
pub fn decide(
    own_identifier: &str,
    marker: Option<&str>,
    has_sync_state: bool,
    is_own_default: bool,
) -> Result<(), OwnerRefusal> {
    let own_is_dev = is_dev_identifier(own_identifier);
    match marker.and_then(parse_marker) {
        Some(owner) if is_dev_identifier(owner) == own_is_dev => Ok(()),
        Some(_) if own_is_dev => Err(OwnerRefusal::ProductionFolder),
        Some(_) => Err(OwnerRefusal::DevFolder),
        None if own_is_dev && has_sync_state && !is_own_default => {
            Err(OwnerRefusal::UnmarkedSyncedFolder)
        }
        None => Ok(()),
    }
}

/// Whether sync has ever written its state into `folder`.
pub fn has_sync_state(folder: &Path) -> bool {
    [SYNC_STATE_FILE, LEGACY_SYNC_STATE_FILE, SYNC_ANCESTRY_FILE]
        .iter()
        .any(|name| folder.join(name).is_file())
}

fn marker_of(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(OWNER_MARKER_FILE)).ok()
}

/// [`decide`] on what `folder` holds, then on the marks around it: the note
/// walk and sync both descend, so a folder inside another build's folder is
/// walked (and uploaded) by that build, and a folder holding another build's
/// folder walks it. Only the ancestors and the direct subfolders are read;
/// a build's folder deeper down is not found.
pub fn check_folder(
    own_identifier: &str,
    folder: &Path,
    is_own_default: bool,
) -> Result<(), OwnerRefusal> {
    decide(
        own_identifier,
        marker_of(folder).as_deref(),
        has_sync_state(folder),
        is_own_default,
    )?;
    let neighbours = folder.ancestors().skip(1).map(Path::to_owned).chain(
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path()),
    );
    for neighbour in neighbours {
        decide(
            own_identifier,
            marker_of(&neighbour).as_deref(),
            false,
            false,
        )?;
    }
    Ok(())
}

/// Marks `folder` as this build's once it is open. Never creates the folder:
/// a chosen folder that vanished stays vanished. Rewritten only when the text
/// differs, so reopening a folder touches nothing.
pub fn claim_folder(own_identifier: &str, folder: &Path) -> std::io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    let marker = folder.join(OWNER_MARKER_FILE);
    let text = format!("{own_identifier}\n");
    if fs::read_to_string(&marker).is_ok_and(|current| current == text) {
        return Ok(());
    }
    fs::write(marker, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROD: &str = "com.futo.notes";
    const DEV: &str = "com.futo.notes.dev";

    fn scratch(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "futo-owner-{label}-{}-{}",
            std::process::id(),
            super::super::now_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        #[serde(rename = "ownIdentifier")]
        own: String,
        marker: Option<String>,
        #[serde(rename = "hasSyncState")]
        has_sync_state: bool,
        #[serde(rename = "isOwnDefault")]
        is_own_default: bool,
        expected: String,
    }

    /// The same cases the Kotlin test reads: one rule, two implementations.
    #[test]
    fn the_rule_matches_the_cross_platform_cases() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            cases: Vec<Case>,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../../tests/conformance/folder-owner.json"
        ))
        .unwrap();
        assert!(!fixture.cases.is_empty());
        for case in fixture.cases {
            let got = match decide(
                &case.own,
                case.marker.as_deref(),
                case.has_sync_state,
                case.is_own_default,
            ) {
                Ok(()) => "accept",
                Err(OwnerRefusal::ProductionFolder) => "production-folder",
                Err(OwnerRefusal::DevFolder) => "dev-folder",
                Err(OwnerRefusal::UnmarkedSyncedFolder) => "unmarked-synced-folder",
            };
            assert_eq!(got, case.expected, "{}", case.name);
        }
    }

    #[test]
    fn claiming_writes_the_identifier_and_the_own_mark_is_accepted() {
        let folder = scratch("own");
        claim_folder(DEV, &folder).unwrap();
        assert_eq!(
            fs::read_to_string(folder.join(OWNER_MARKER_FILE)).unwrap(),
            format!("{DEV}\n")
        );
        assert_eq!(check_folder(DEV, &folder, false), Ok(()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_dev_build_refuses_a_folder_a_production_install_marked() {
        let folder = scratch("prod-marked");
        claim_folder(PROD, &folder).unwrap();
        assert_eq!(
            check_folder(DEV, &folder, false),
            Err(OwnerRefusal::ProductionFolder)
        );
        // Not even its own default folder may be a production folder.
        assert_eq!(
            check_folder(DEV, &folder, true),
            Err(OwnerRefusal::ProductionFolder)
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_production_build_refuses_a_folder_a_dev_build_marked() {
        let folder = scratch("dev-marked");
        claim_folder(DEV, &folder).unwrap();
        assert_eq!(
            check_folder(PROD, &folder, false),
            Err(OwnerRefusal::DevFolder)
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_unmarked_folder_with_sync_state_is_refused_by_dev_unless_it_is_its_default() {
        let folder = scratch("unmarked-synced");
        fs::write(folder.join(SYNC_STATE_FILE), "{}").unwrap();
        assert_eq!(
            check_folder(DEV, &folder, false),
            Err(OwnerRefusal::UnmarkedSyncedFolder)
        );
        assert_eq!(check_folder(DEV, &folder, true), Ok(()));
        assert_eq!(check_folder(PROD, &folder, false), Ok(()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_folder_inside_or_holding_the_other_builds_folder_is_refused() {
        let outer = scratch("outer");
        let inner = outer.join("Notes");
        fs::create_dir_all(inner.join("Deeper")).unwrap();
        claim_folder(PROD, &inner).unwrap();
        // Holding it.
        assert_eq!(
            check_folder(DEV, &outer, false),
            Err(OwnerRefusal::ProductionFolder)
        );
        // Inside it.
        assert_eq!(
            check_folder(DEV, &inner.join("Deeper"), false),
            Err(OwnerRefusal::ProductionFolder)
        );
        // Its own kind is fine either way.
        assert_eq!(check_folder(PROD, &outer, false), Ok(()));
        fs::remove_dir_all(outer).unwrap();
    }

    #[test]
    fn claiming_never_creates_a_vanished_folder_and_is_idempotent() {
        let folder = scratch("vanished");
        fs::remove_dir_all(&folder).unwrap();
        claim_folder(DEV, &folder).unwrap();
        assert!(!folder.exists());

        fs::create_dir_all(&folder).unwrap();
        claim_folder(DEV, &folder).unwrap();
        let first = fs::metadata(folder.join(OWNER_MARKER_FILE))
            .unwrap()
            .modified()
            .unwrap();
        claim_folder(DEV, &folder).unwrap();
        let again = fs::metadata(folder.join(OWNER_MARKER_FILE))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(first, again);
        fs::remove_dir_all(folder).unwrap();
    }
}
