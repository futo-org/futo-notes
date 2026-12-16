//! The owner mark's side of the vault location: refusing a folder the other kind
//! of build owns (`futo_notes_core::files::folder_owner`), at pick and at launch.

use std::path::Path;

use tauri::AppHandle;

/// The opening of the error a folder another kind of build owns gets, at pick
/// and at launch. The frontend tells it by this opening (`isFolderOwnerRefusal`
/// in src/lib/platform/tauri/vaultCommands.ts), pinned on both sides by
/// tests/conformance/constants.json.
pub(super) const FOLDER_OWNER_REFUSED: &str = "FUTO Notes won't open that folder";

/// What this build's owner marks say about `folder` (`futo_notes_core::files::
/// folder_owner`): a development build never opens a production install's
/// folder and a production build never opens a development build's, because a
/// reset or an edit there would reach the other's real notes. The build's own
/// default folder and anything inside `FUTO_NOTES_DATA_DIR` are exempt from the
/// unmarked-but-synced rule only; a mark naming the other kind always refuses.
pub(super) fn owner_refusal(
    app: &AppHandle,
    folder: &Path,
) -> Option<futo_notes_core::files::folder_owner::OwnerRefusal> {
    let resolve = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let folder_now = resolve(folder);
    let is_own_default = super::default_root(app)
        .is_ok_and(|default| resolve(&default) == folder_now)
        || super::environment_data_dir()
            .is_some_and(|data_dir| folder_now.starts_with(resolve(&data_dir)));
    futo_notes_core::files::folder_owner::check_folder(
        &app.config().identifier,
        folder,
        is_own_default,
    )
    .err()
}

fn owner_refusal_message(
    refusal: futo_notes_core::files::folder_owner::OwnerRefusal,
    folder: &Path,
) -> String {
    use futo_notes_core::files::folder_owner::OwnerRefusal;
    let reason = match refusal {
        OwnerRefusal::ProductionFolder => "a production install of FUTO Notes uses it",
        OwnerRefusal::DevFolder => "a development build of FUTO Notes uses it",
        OwnerRefusal::UnmarkedSyncedFolder => {
            "it holds sync state that may belong to a production install"
        }
    };
    format!(
        "{FOLDER_OWNER_REFUSED} {}: {reason}. Choose another folder.",
        crate::portal_vault::display_path(folder)
    )
}

/// `root` as every command sees it, once this build may open it. Every command
/// asks for the root and the check reads the folders around it, so a root that
/// passed is not checked again this run. A saved override can name a folder
/// another kind of build owns (picked by an older build, or marked since):
/// refused at launch, as at pick.
pub(super) fn open(
    app: &AppHandle,
    root: std::path::PathBuf,
) -> Result<std::path::PathBuf, String> {
    static OPENED: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    let mut opened = OPENED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if opened.as_deref() != Some(root.as_path()) {
        ensure_folder_is_ours(app, &root)?;
        // Best effort: a folder that cannot take the mark is still the user's.
        let _ = futo_notes_core::files::folder_owner::claim_folder(&app.config().identifier, &root);
        *opened = Some(root.clone());
    }
    Ok(root)
}

/// Whether `vault_status` reports the vault folder as another build's.
pub(super) fn refused_in_status(app: &AppHandle, custom: Option<std::path::PathBuf>) -> bool {
    custom
        .or_else(|| super::default_root(app).ok())
        .is_some_and(|folder| folder.is_dir() && owner_refusal(app, &folder).is_some())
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
            (OwnerRefusal::DevFolder, "development build"),
            (OwnerRefusal::UnmarkedSyncedFolder, "sync state"),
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
}
