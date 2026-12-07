//! The one place a vault may not go: the app's own data folder, which holds the
//! sync secrets fallback file (`sync::password_store`).

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

/// The opening of the error a pick inside the app's own data folder gets. The
/// frontend tells it from other failures by this opening
/// (`isAppDataFolderRefusal` in src/lib/platform/tauri/vaultCommands.ts), pinned
/// on both sides by tests/conformance/constants.json.
pub(super) const APP_DATA_FOLDER_REFUSED: &str = "FUTO Notes keeps its own data in";

/// The folders a vault may not be: the app data dir holds the sync secrets
/// file (`password_store`), the vault override and the instance journal, and a
/// vault there would sync, list or back them up.
pub(super) struct AppDataFolders {
    /// This build's app data dir (`com.futo.notes`, `com.futo.notes.dev`):
    /// refused, and every folder inside it.
    app_data: PathBuf,
    /// Where the sync secrets are kept: refused, and every folder inside it.
    secrets: PathBuf,
    /// The folder those secrets sit in ([`crate::sync::password_store::data_dir`]):
    /// refused itself. Normally `app_data`; a `FUTO_NOTES_DATA_DIR` run keeps its
    /// default and puppet vaults inside it on purpose, so only that folder itself
    /// is refused there.
    secrets_base: PathBuf,
}

impl AppDataFolders {
    pub(super) fn of(app: &AppHandle) -> Result<Self, String> {
        let secrets_base = crate::sync::password_store::data_dir(app)?;
        Ok(Self {
            app_data: app
                .path()
                .app_data_dir()
                .map_err(|error| error.to_string())?,
            secrets: crate::sync::password_store::secrets_dir(&secrets_base),
            secrets_base,
        })
    }
}

/// Refuses a vault folder that is, or is inside, the app's own data folder,
/// judged by where each path resolves with symlinks followed. A path that does
/// not resolve is compared as given. A document-portal pick is judged by the
/// host folder behind it too, since its own path stays under the portal mount.
pub(super) fn ensure_outside_app_data(
    directory: &std::path::Path,
    folders: &AppDataFolders,
) -> Result<(), String> {
    let resolve = |path: &std::path::Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let refused = |path: &std::path::Path| {
        let picked = resolve(path);
        picked.starts_with(resolve(&folders.app_data))
            || picked.starts_with(resolve(&folders.secrets))
            || picked == resolve(&folders.secrets_base)
    };
    let behind_portal = crate::portal_vault::is_portal_path(directory)
        .then(|| crate::portal_vault::host_path(directory))
        .flatten();
    if refused(directory) || behind_portal.as_deref().is_some_and(refused) {
        return Err(format!(
            "{APP_DATA_FOLDER_REFUSED} {}; choose a folder outside it",
            crate::portal_vault::display_path(&folders.app_data)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "futo-vault-{label}-{}-{}",
            std::process::id(),
            futo_notes_core::files::now_ms()
        ))
    }

    #[test]
    fn app_data_folder_refused_opening_matches_cross_language_constant() {
        let json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/conformance/constants.json"
        ))
        .expect("fixture is valid JSON");
        assert_eq!(
            Some(APP_DATA_FOLDER_REFUSED),
            json["appDataFolderRefusedOpening"].as_str(),
            "APP_DATA_FOLDER_REFUSED drifted from tests/conformance/constants.json"
        );
    }

    /// The app data dir holds the sync secrets file: a vault there, or inside it,
    /// would list, sync or back them up. A sibling whose name merely starts the
    /// same is someone else's folder.
    #[test]
    fn the_app_data_folder_and_folders_inside_it_are_refused_as_a_vault() {
        let base = scratch("app-data-refusal");
        let app_data = base.join("com.futo.notes");
        let sibling = base.join("com.futo.notes-other");
        fs::create_dir_all(app_data.join("inside")).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let folders = AppDataFolders {
            secrets: app_data.join(".sync-secrets"),
            secrets_base: app_data.clone(),
            app_data: app_data.clone(),
        };

        let refused = ensure_outside_app_data(&app_data, &folders).unwrap_err();
        assert!(
            refused.starts_with(APP_DATA_FOLDER_REFUSED),
            "got {refused}"
        );
        assert!(ensure_outside_app_data(&app_data.join("inside"), &folders).is_err());
        assert!(ensure_outside_app_data(&sibling, &folders).is_ok());
        assert!(ensure_outside_app_data(&base, &folders).is_ok());
        #[cfg(unix)]
        {
            let link = base.join("link-to-app-data");
            std::os::unix::fs::symlink(&app_data, &link).unwrap();
            assert!(
                ensure_outside_app_data(&link, &folders).is_err(),
                "a symlink into the app data dir is refused"
            );
        }
        fs::remove_dir_all(&base).unwrap();
    }

    /// A `FUTO_NOTES_DATA_DIR` run keeps the secrets in that folder and its
    /// vaults inside it: the folder itself and the secrets folder are refused,
    /// a vault beside them is not.
    #[test]
    fn with_a_data_dir_override_only_the_secrets_folder_and_its_parent_are_refused() {
        let base = scratch("override-refusal");
        let data_dir = base.join("worktree-data");
        fs::create_dir_all(data_dir.join("notes")).unwrap();
        fs::create_dir_all(data_dir.join(".sync-secrets")).unwrap();
        let folders = AppDataFolders {
            app_data: base.join("com.futo.notes.dev"),
            secrets: data_dir.join(".sync-secrets"),
            secrets_base: data_dir.clone(),
        };

        assert!(ensure_outside_app_data(&data_dir, &folders).is_err());
        assert!(ensure_outside_app_data(&data_dir.join(".sync-secrets"), &folders).is_err());
        assert!(ensure_outside_app_data(&data_dir.join("notes"), &folders).is_ok());
        assert!(ensure_outside_app_data(&base.join("com.futo.notes.dev/x"), &folders).is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
