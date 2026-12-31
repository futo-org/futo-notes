use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::{AppHandle, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

const SCHEME: &str = "futonotes";
const MIME_TYPE: &str = "x-scheme-handler/futonotes";
const PACKAGED_DESKTOP_ID: &str = "futo-notes-tauri.desktop";
const SYSTEM_DESKTOP_ENTRY: &str = "/usr/share/applications/futo-notes-tauri.desktop";
const FLATPAK_DESKTOP_ENTRY: &str = "/app/share/applications/futo-notes-tauri.desktop";

pub(crate) fn install(app: &AppHandle) {
    let flatpak = crate::platform_integration::is_flatpak();
    let appimage = std::env::var_os("APPIMAGE").is_some() || std::env::var_os("APPDIR").is_some();
    let desktop_entry = packaged_desktop_entry(flatpak);

    if should_register_at_runtime(
        flatpak,
        appimage,
        cfg!(debug_assertions),
        desktop_entry.is_none(),
    ) {
        register_at_runtime(app);
        return;
    }

    if desktop_entry.is_some() {
        migrate_packaged_install(app, flatpak);
    }
}

fn packaged_desktop_entry(flatpak: bool) -> Option<PathBuf> {
    let path = PathBuf::from(if flatpak {
        FLATPAK_DESKTOP_ENTRY
    } else {
        SYSTEM_DESKTOP_ENTRY
    });
    let contents = fs::read_to_string(&path).ok()?;
    desktop_entry_handles_scheme(&contents).then_some(path)
}

fn should_register_at_runtime(
    flatpak: bool,
    appimage: bool,
    debug_build: bool,
    has_packaged_entry: bool,
) -> bool {
    appimage || (!flatpak && debug_build) || !has_packaged_entry
}

fn desktop_entry_handles_scheme(contents: &str) -> bool {
    let mime_types = desktop_field(contents, "MimeType").unwrap_or_default();
    let exec = desktop_field(contents, "Exec").unwrap_or_default();
    mime_types.split(';').any(|mime| mime == MIME_TYPE)
        && exec.split_ascii_whitespace().any(|field| field == "%u")
}

fn desktop_field<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let (field, value) = line.split_once('=')?;
        (field == key).then_some(value)
    })
}

fn migrate_packaged_install(app: &AppHandle, flatpak: bool) {
    let Ok(executable) = std::env::current_exe() else {
        return;
    };
    let Some(executable_name) = executable.file_name() else {
        return;
    };
    let legacy_id = format!("{}-handler.desktop", executable_name.to_string_lossy());
    let applications_dir = match app.path().data_dir() {
        Ok(path) => path.join("applications"),
        Err(error) => {
            futo_notes_core::log_to_stderr!(
                "[license] cannot locate user desktop entries for deep-link migration: {error}"
            );
            return;
        }
    };
    let legacy_path = applications_dir.join(&legacy_id);
    let legacy_is_ours = fs::read_to_string(&legacy_path)
        .is_ok_and(|contents| is_plugin_handler(&contents, &executable));

    if !flatpak {
        let current_default = match query_default_handler() {
            Ok(default) => default,
            Err(error) => {
                futo_notes_core::log_to_stderr!(
                    "[license] cannot inspect the futonotes URL handler during migration: {error}"
                );
                return;
            }
        };
        if should_select_packaged_default(current_default.as_deref(), &legacy_id) {
            if let Err(error) = set_default_handler(PACKAGED_DESKTOP_ID) {
                futo_notes_core::log_to_stderr!(
                    "[license] cannot select the packaged futonotes URL handler: {error}"
                );
                return;
            }
        }
    }

    if !legacy_is_ours {
        return;
    }

    if let Err(error) = app.deep_link().unregister(SCHEME) {
        futo_notes_core::log_to_stderr!(
            "[license] cannot unregister the old futonotes URL handler: {error}"
        );
        return;
    }

    let still_ours = fs::read_to_string(&legacy_path)
        .is_ok_and(|contents| is_plugin_handler_identity(&contents, &executable));
    if !still_ours {
        return;
    }
    if let Err(error) = fs::remove_file(&legacy_path) {
        futo_notes_core::log_to_stderr!(
            "[license] cannot remove the old futonotes desktop entry: {error}"
        );
        return;
    }

    refresh_user_desktop_cache(&applications_dir);
    futo_notes_core::log_to_stderr!(
        "[license] migrated the futonotes URL handler to {PACKAGED_DESKTOP_ID}"
    );
}

fn is_plugin_handler(contents: &str, executable: &Path) -> bool {
    is_plugin_handler_identity(contents, executable)
        && desktop_field(contents, "MimeType")
            .unwrap_or_default()
            .split(';')
            .any(|mime| mime == MIME_TYPE)
}

fn is_plugin_handler_identity(contents: &str, executable: &Path) -> bool {
    let expected_exec = format!("\"{}\" %u", executable.to_string_lossy());
    desktop_field(contents, "Type") == Some("Application")
        && desktop_field(contents, "Name") == Some("FUTO Notes")
        && desktop_field(contents, "Exec") == Some(expected_exec.as_str())
        && desktop_field(contents, "NoDisplay") == Some("true")
}

fn should_select_packaged_default(current_default: Option<&str>, legacy_id: &str) -> bool {
    current_default.is_none_or(str::is_empty) || current_default == Some(legacy_id)
}

fn query_default_handler() -> Result<Option<String>, String> {
    let output = Command::new("xdg-mime")
        .args(["query", "default", MIME_TYPE])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("xdg-mime query exited with {}", output.status));
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!value.is_empty()).then_some(value))
}

fn set_default_handler(desktop_id: &str) -> Result<(), String> {
    let status = Command::new("xdg-mime")
        .args(["default", desktop_id, MIME_TYPE])
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("xdg-mime default exited with {status}"))
    }
}

fn refresh_user_desktop_cache(applications_dir: &Path) {
    match Command::new("update-desktop-database")
        .arg(applications_dir)
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => {
            futo_notes_core::log_to_stderr!("[license] desktop cache refresh exited with {status}")
        }
        Err(error) => futo_notes_core::log_to_stderr!(
            "[license] cannot refresh the user desktop cache: {error}"
        ),
    }
}

fn register_at_runtime(app: &AppHandle) {
    if let Err(error) = app.deep_link().register_all() {
        futo_notes_core::log_to_stderr!(
            "[license] could not register the futonotes scheme: {error}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGED_ENTRY: &str = include_str!("../../linux/futo-notes-tauri.desktop");
    const LEGACY_ENTRY: &str = "[Desktop Entry]\nType=Application\nName=FUTO Notes\nExec=\"/usr/bin/futo-notes-tauri\" %u\nTerminal=false\nMimeType=x-scheme-handler/futonotes;\nNoDisplay=true\n";

    #[test]
    fn packaged_entry_declares_the_scheme_and_forwards_the_url() {
        assert!(desktop_entry_handles_scheme(PACKAGED_ENTRY));
        assert!(!desktop_entry_handles_scheme(
            "[Desktop Entry]\nExec=futo-notes-tauri\nMimeType=x-scheme-handler/futonotes;\n"
        ));
    }

    #[test]
    fn runtime_registration_is_limited_to_appimages_development_or_missing_packaged_entries() {
        assert!(should_register_at_runtime(false, true, false, true));
        assert!(should_register_at_runtime(false, false, true, true));
        assert!(should_register_at_runtime(false, false, false, false));
        assert!(!should_register_at_runtime(false, false, false, true));
        assert!(!should_register_at_runtime(true, false, false, true));
    }

    #[test]
    fn recognizes_only_the_plugin_generated_handler_for_this_executable() {
        let executable = Path::new("/usr/bin/futo-notes-tauri");
        assert!(is_plugin_handler(LEGACY_ENTRY, executable));
        assert!(!is_plugin_handler(
            &LEGACY_ENTRY.replace("/usr/bin/futo-notes-tauri", "/opt/other-app"),
            executable
        ));
        assert!(!is_plugin_handler(
            &LEGACY_ENTRY.replace("FUTO Notes", "Other App"),
            executable
        ));
    }

    #[test]
    fn migrate_default_only_if_unset_or_still_pointing_at_the_legacy_entry() {
        assert!(should_select_packaged_default(
            None,
            "futo-notes-tauri-handler.desktop"
        ));
        assert!(should_select_packaged_default(
            Some("futo-notes-tauri-handler.desktop"),
            "futo-notes-tauri-handler.desktop"
        ));
        assert!(!should_select_packaged_default(
            Some("other-app.desktop"),
            "futo-notes-tauri-handler.desktop"
        ));
    }
}
