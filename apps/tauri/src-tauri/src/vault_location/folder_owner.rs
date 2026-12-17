//! The owner mark's side of the vault location: refusing a folder the other kind
//! of build owns (`futo_notes_core::files::folder_owner`), at pick and at launch.

use std::path::Path;
use std::sync::Arc;

use futo_notes_core::files::folder_owner::{ClaimError, Reach};
use tauri::AppHandle;

/// The opening of the error a folder another kind of build owns gets, at pick
/// and at launch. The frontend tells it by this opening (`isFolderOwnerRefusal`
/// in src/lib/platform/tauri/vaultCommands.ts), pinned on both sides by
/// tests/conformance/constants.json.
pub(super) const FOLDER_OWNER_REFUSED: &str = "FUTO Notes won't open that folder";

/// What this build's owner marks say about `folder` (`futo_notes_core::files::
/// folder_owner`): a development build never opens a production install's folder
/// (or one around or inside it), because a reset or an edit there would reach real
/// notes. A production build is never refused. The build's own default folder and
/// anything inside `FUTO_NOTES_DATA_DIR` are exempt from the unmarked-but-synced
/// rule only; a production mark always refuses. The core resolves `folder`
/// (symlinked ancestors included) before it reads any mark.
pub(super) fn owner_refusal(
    app: &AppHandle,
    folder: &Path,
) -> Option<futo_notes_core::files::folder_owner::OwnerRefusal> {
    refusal_for(&Build::of(app), folder)
}

/// What the owner rule needs to know about the running build.
struct Build {
    identifier: String,
    default_root: Option<std::path::PathBuf>,
    data_dir: Option<std::path::PathBuf>,
}

impl Build {
    fn of(app: &AppHandle) -> Self {
        Self {
            identifier: app.config().identifier.clone(),
            default_root: super::default_root(app).ok(),
            data_dir: super::environment_data_dir(),
        }
    }
}

fn refusal_for(
    build: &Build,
    folder: &Path,
) -> Option<futo_notes_core::files::folder_owner::OwnerRefusal> {
    refusal_reaching(build, folder, Reach::Visible)
}

fn refusal_reaching(
    build: &Build,
    folder: &Path,
    reach: Reach,
) -> Option<futo_notes_core::files::folder_owner::OwnerRefusal> {
    let resolve = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let folder_now = resolve(folder);
    let is_own_default = build
        .default_root
        .as_deref()
        .is_some_and(|default| resolve(default) == folder_now)
        || build
            .data_dir
            .as_deref()
            .is_some_and(|data_dir| folder_now.starts_with(resolve(data_dir)));
    futo_notes_core::files::folder_owner::check_folder_reaching(
        &build.identifier,
        &folder_now,
        is_own_default,
        reach,
    )
    .err()
}

fn owner_refusal_message(
    refusal: futo_notes_core::files::folder_owner::OwnerRefusal,
    folder: &Path,
) -> String {
    format!(
        "{FOLDER_OWNER_REFUSED} {}: {}. Choose another folder.",
        crate::portal_vault::display_path(folder),
        refusal.reason()
    )
}

/// `root` as every command sees it, once this build may open it. A saved
/// override can name a folder a production install owns (picked by an older
/// build, or marked since): refused at launch, as at pick. Asked again on every
/// resolve, never remembered by pathname: the folder at a path can be replaced.
/// A production build is never refused, so for it this only writes the mark.
pub(super) fn open(
    app: &AppHandle,
    root: std::path::PathBuf,
) -> Result<std::path::PathBuf, String> {
    open_as(&Build::of(app), root)
}

fn open_as(build: &Build, root: std::path::PathBuf) -> Result<std::path::PathBuf, String> {
    if let Some(refusal) = refusal_for(build, &root) {
        return Err(owner_refusal_message(refusal, &root));
    }
    // Best effort for a folder that cannot take the mark: it is still the user's.
    // A mark another kind of build wrote, or one that is a link, is not.
    if let Err(ClaimError::Refused(refusal)) =
        futo_notes_core::files::folder_owner::claim_folder(&build.identifier, &root)
    {
        return Err(owner_refusal_message(refusal, &root));
    }
    Ok(root)
}

/// Whether `vault_status` reports the vault folder as another build's.
pub(super) fn refused_in_status(app: &AppHandle, custom: Option<std::path::PathBuf>) -> bool {
    custom
        .or_else(|| super::default_root(app).ok())
        .is_some_and(|folder| folder.is_dir() && owner_refusal(app, &folder).is_some())
}

/// The sync engine's veto over its vault folder (`SyncSession::set_root_guard`):
/// the same rule as every command's resolve, asked before each cycle, connect and
/// disconnect. The engine keeps the root it was started with for as long as live
/// sync runs, so without this a folder replaced by a production install's after
/// `start_live` would be synced into and written to. Reads only: unlike [`open`]
/// it leaves no mark.
pub(crate) fn sync_root_guard(app: &AppHandle) -> Arc<futo_notes_sync::RootGuard> {
    let app = app.clone();
    guard_with(move || Build::of(&app))
}

fn guard_with(
    build: impl Fn() -> Build + Send + Sync + 'static,
) -> Arc<futo_notes_sync::RootGuard> {
    Arc::new(move |root: &Path| match refusal_for(&build(), root) {
        Some(refusal) => Err(owner_refusal_message(refusal, root)),
        None => Ok(()),
    })
}

/// The note store's veto over its root (`LocalNoteStore::set_owner_guard`): the
/// same rule, asked before a Full reset (which clears dot-folders too, so it
/// reads them) and before every editor save (which reads the root and its
/// ancestors only). Installed on every store this app builds: a production build
/// is never refused, so for it the guard always answers yes.
pub(crate) fn store_owner_guard(app: &AppHandle) -> Arc<futo_notes_store::OwnerGuard> {
    let app = app.clone();
    store_guard_with(move || Build::of(&app))
}

fn store_guard_with(
    build: impl Fn() -> Build + Send + Sync + 'static,
) -> Arc<futo_notes_store::OwnerGuard> {
    Arc::new(
        move |root: &Path, reach: Reach| match refusal_reaching(&build(), root, reach) {
            Some(refusal) => Err(owner_refusal_message(refusal, root)),
            None => Ok(()),
        },
    )
}

/// Why a Full reset of the vault folder is refused, `None` when it may run: the
/// owner rule read as far as the reset clears (dot-folders too), on the folder as
/// it resolves now, creating and marking nothing. Asked before the store is
/// opened, because opening it over a refused folder fails first with a plain
/// error. `None` too when the folder cannot be resolved: opening reports that.
pub(crate) fn reset_refusal(app: &AppHandle) -> Option<String> {
    let root = super::resolve_root(super::load_override(app), || super::default_root(app)).ok()?;
    reset_refusal_as(&Build::of(app), &root)
}

fn reset_refusal_as(build: &Build, folder: &Path) -> Option<String> {
    refusal_reaching(build, folder, Reach::Everything)
        .map(|refusal| owner_refusal_message(refusal, folder))
}

pub(super) fn ensure_folder_is_ours(app: &AppHandle, folder: &Path) -> Result<(), String> {
    match owner_refusal(app, folder) {
        Some(refusal) => Err(owner_refusal_message(refusal, folder)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "futo-vault-{label}-{}-{}",
            std::process::id(),
            futo_notes_core::files::now_ms()
        ))
    }

    #[test]
    fn folder_owner_refusal_opening_matches_cross_language_constant() {
        let json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/conformance/constants.json"
        ))
        .expect("fixture is valid JSON");
        assert_eq!(
            Some(FOLDER_OWNER_REFUSED),
            json["folderOwnerRefusedOpening"].as_str(),
            "FOLDER_OWNER_REFUSED drifted from tests/conformance/constants.json"
        );
    }

    /// Each refusal names why, and the folder as the user knows it.
    #[test]
    fn an_owner_refusal_says_whose_folder_it_is() {
        use futo_notes_core::files::folder_owner::OwnerRefusal;
        let folder = scratch("owned");
        for (refusal, reason) in [
            (OwnerRefusal::ProductionFolder, "production install"),
            (OwnerRefusal::UnmarkedSyncedFolder, "sync state"),
            (OwnerRefusal::TreeTooLarge, "too many folders"),
            (OwnerRefusal::UnsafeMarker, "link"),
        ] {
            let message = owner_refusal_message(refusal, &folder);
            assert!(message.starts_with(FOLDER_OWNER_REFUSED), "{message}");
            assert!(message.contains(reason), "{message}");
            assert!(message.contains(&folder.display().to_string()), "{message}");
        }
    }

    /// A folder the other kind of build owns is unavailable, with the reason
    /// carried to the banner, even though it exists.
    #[test]
    fn a_folder_owned_by_the_other_kind_of_build_is_unavailable_and_says_so() {
        let existing = scratch("owned-status");
        std::fs::create_dir_all(&existing).unwrap();
        let status =
            super::super::status_of(Some(existing.clone()), Err("unused".into()), false, true);
        assert!(!status.available);
        assert!(status.folder_refused);
        std::fs::remove_dir_all(existing).unwrap();
    }

    #[test]
    fn a_dev_identifier_never_defaults_to_the_production_folder() {
        assert_eq!(
            super::super::default_folder_name(true, "com.futo.notes.dev"),
            "fake-notes"
        );
        assert_eq!(
            super::super::default_folder_name(true, "com.futo.notes"),
            "fake-notes"
        );
        // The release-mode localdev build: dev identifier, no debug assertions.
        assert_eq!(
            super::super::default_folder_name(false, "com.futo.notes.dev"),
            "fake-notes"
        );
        assert_eq!(
            super::super::default_folder_name(false, "com.futo.notes"),
            "futo-notes"
        );
    }

    const PROD: &str = "com.futo.notes";
    const DEV: &str = "com.futo.notes.dev";

    fn build(identifier: &str) -> Build {
        Build {
            identifier: identifier.to_owned(),
            default_root: None,
            data_dir: None,
        }
    }

    /// The approval of one folder is never carried over to whatever replaces it
    /// at the same path: every resolve asks again.
    #[test]
    fn a_folder_replaced_by_a_production_folder_at_the_same_path_is_refused_on_the_next_open() {
        let dev = build(DEV);
        let path = scratch("replaced");
        std::fs::create_dir_all(&path).unwrap();
        assert_eq!(open_as(&dev, path.clone()), Ok(path.clone()));
        std::fs::remove_dir_all(&path).unwrap();
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join(futo_notes_core::files::folder_owner::OWNER_MARKER_FILE),
            format!("{PROD}\n"),
        )
        .unwrap();
        let error = open_as(&dev, path.clone()).unwrap_err();
        assert!(error.starts_with(FOLDER_OWNER_REFUSED), "{error}");
        std::fs::remove_dir_all(path).unwrap();
    }

    /// A production build opens any folder and leaves a dev mark alone.
    #[test]
    fn a_production_build_opens_a_dev_marked_folder() {
        let path = scratch("prod-opens-dev");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join(futo_notes_core::files::folder_owner::OWNER_MARKER_FILE),
            format!("{DEV}\n"),
        )
        .unwrap();
        assert_eq!(open_as(&build(PROD), path.clone()), Ok(path.clone()));
        std::fs::remove_dir_all(path).unwrap();
    }

    /// The engine holds its root for as long as live sync runs: a folder a
    /// production install came to own since is refused by the guard it asks
    /// before every cycle, and a production build is never refused.
    #[test]
    fn the_sync_guard_refuses_a_folder_that_became_production_owned() {
        let path = scratch("sync-guard");
        std::fs::create_dir_all(&path).unwrap();
        let dev = guard_with(|| build(DEV));
        let prod = guard_with(|| build(PROD));
        assert_eq!(dev(&path), Ok(()));
        std::fs::write(
            path.join(futo_notes_core::files::folder_owner::OWNER_MARKER_FILE),
            format!("{PROD}\n"),
        )
        .unwrap();
        let refused = dev(&path).unwrap_err();
        assert!(refused.starts_with(FOLDER_OWNER_REFUSED), "{refused}");
        assert_eq!(prod(&path), Ok(()));
        std::fs::remove_dir_all(path).unwrap();
    }

    /// The store's guard reads as far as it is asked: a production vault under a
    /// dot-folder is only in the way of a reset that clears dot-folders.
    #[test]
    fn the_store_guard_reads_dot_folders_only_when_asked_to() {
        let path = scratch("store-guard");
        let hidden = path.join(".private").join("Notes");
        std::fs::create_dir_all(&hidden).unwrap();
        futo_notes_core::files::folder_owner::claim_folder(PROD, &hidden).unwrap();
        let dev = store_guard_with(|| build(DEV));
        assert_eq!(dev(&path, Reach::Spine), Ok(()));
        assert_eq!(dev(&path, Reach::Visible), Ok(()));
        let refused = dev(&path, Reach::Everything).unwrap_err();
        assert!(refused.starts_with(FOLDER_OWNER_REFUSED), "{refused}");
        let prod = store_guard_with(|| build(PROD));
        assert_eq!(prod(&path, Reach::Everything), Ok(()));
        std::fs::remove_dir_all(path).unwrap();
    }

    /// A Full reset's check refuses, as a refusal, every folder the store's open
    /// refuses: a production mark at the root, on an ancestor, or in a visible
    /// subfolder fails the open first, and a check that opened the store first
    /// reported that as a plain failure (2.0.8 QA, D7b). It also reads hidden
    /// folders, which the open does not.
    #[test]
    fn a_reset_check_refuses_every_folder_the_store_open_refuses() {
        let dev = build(DEV);
        for mark in ["", "proj", "..", ".private/Notes"] {
            let base = scratch("reset-check");
            let root = base.join("Notes");
            std::fs::create_dir_all(root.join("proj")).unwrap();
            std::fs::create_dir_all(root.join(".private").join("Notes")).unwrap();
            let marked = root.join(mark).canonicalize().unwrap();
            futo_notes_core::files::folder_owner::claim_folder(PROD, &marked).unwrap();
            let refused = reset_refusal_as(&dev, &root);
            assert!(
                refused
                    .as_deref()
                    .is_some_and(|reason| reason.starts_with(FOLDER_OWNER_REFUSED)),
                "mark at {mark:?}: {refused:?}"
            );
            assert_eq!(
                open_as(&dev, root.clone()).is_err(),
                !mark.starts_with(".p"),
                "mark at {mark:?}"
            );
            assert_eq!(reset_refusal_as(&build(PROD), &root), None);
            std::fs::remove_dir_all(base).unwrap();
        }
        let clean = scratch("reset-check-clean");
        std::fs::create_dir_all(&clean).unwrap();
        assert_eq!(reset_refusal_as(&dev, &clean), None);
        std::fs::remove_dir_all(clean).unwrap();
    }

    /// The reset check is the whole desktop preflight, so it must write nothing:
    /// no mark in an unmarked folder, no folder made where there is none.
    #[test]
    fn a_reset_check_writes_nothing() {
        let unmarked = scratch("reset-check-unmarked");
        std::fs::create_dir_all(&unmarked).unwrap();
        assert_eq!(reset_refusal_as(&build(DEV), &unmarked), None);
        assert_eq!(std::fs::read_dir(&unmarked).unwrap().count(), 0);
        let absent = scratch("reset-check-absent");
        assert_eq!(reset_refusal_as(&build(DEV), &absent), None);
        assert!(!absent.exists());
        std::fs::remove_dir_all(unmarked).unwrap();
    }

    /// A production build opens a dev-marked folder and takes its mark over, so
    /// the dev build that marked it first now refuses it.
    #[test]
    fn a_production_open_of_a_dev_marked_folder_makes_it_production_owned() {
        let path = scratch("takeover");
        std::fs::create_dir_all(&path).unwrap();
        assert_eq!(open_as(&build(DEV), path.clone()), Ok(path.clone()));
        assert_eq!(open_as(&build(PROD), path.clone()), Ok(path.clone()));
        let error = open_as(&build(DEV), path.clone()).unwrap_err();
        assert!(error.starts_with(FOLDER_OWNER_REFUSED), "{error}");
        std::fs::remove_dir_all(path).unwrap();
    }

    /// The path the user typed is not the folder: a symlinked ancestor must not
    /// hide the production mark below it.
    #[cfg(unix)]
    #[test]
    fn a_path_through_a_symlinked_ancestor_is_judged_by_where_it_resolves() {
        let real = scratch("real");
        let vault = real.join("Notes");
        std::fs::create_dir_all(vault.join("Sub")).unwrap();
        futo_notes_core::files::folder_owner::claim_folder(PROD, &vault).unwrap();
        let home = scratch("home");
        std::fs::create_dir_all(&home).unwrap();
        std::os::unix::fs::symlink(&real, home.join("shortcut")).unwrap();
        let through = home.join("shortcut").join("Notes").join("Sub");
        assert!(refusal_for(&build(DEV), &through).is_some());
        assert!(refusal_for(&build(PROD), &through).is_none());
        std::fs::remove_dir_all(real).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }
}
