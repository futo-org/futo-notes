//! What this computer is called on the sync server, and the id that keeps it
//! one row in Devices & access.
//!
//! The name is the hostname; the id is random, made once and kept in the app
//! data dir (not the vault: a vault copied to another computer must not carry
//! this one's id with it). Both go to `futo_notes_sync::set_device_identity`
//! at startup, before the frontend can sign in, and every later login sends
//! them. The rule for what the server does with them is the sync crate's.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

const DEVICE_ID_FILE: &str = "device-id";

/// What this computer calls itself, wherever a device is named: Devices &
/// access on the server, and the QR pairing sheet on another device.
///
/// Its hostname, without the local domain a network appends
/// (`giantmac.localdomain` reads as `giantmac`), followed by the OS, since one
/// person's laptop often runs two. A machine with no readable hostname still
/// says something.
pub(crate) fn computer_name() -> String {
    let host = gethostname::gethostname()
        .into_string()
        .ok()
        .and_then(|name| name.trim().split('.').next().map(str::to_owned))
        .filter(|name| !name.is_empty());
    let os = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    };
    match host {
        Some(host) => format!("{host} ({os})"),
        None => format!("Desktop ({os})"),
    }
}

/// The app data dir, or `FUTO_NOTES_DATA_DIR` when a run is sandboxed: the
/// same base the instance journal uses, so dev and release ids never mix (M3).
fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    crate::vault_location::environment_data_dir().map_or_else(
        || app.path().app_data_dir().map_err(|error| error.to_string()),
        Ok,
    )
}

/// This install's device id: the one in `directory`, or a new one written
/// there. An unreadable or malformed file is replaced; one that cannot be
/// written still yields an id for this run.
fn device_id(directory: &Path) -> String {
    let path = directory.join(DEVICE_ID_FILE);
    if let Some(existing) = std::fs::read_to_string(&path)
        .ok()
        .map(|raw| raw.trim().to_owned())
        .filter(|id| is_device_id(id))
    {
        return existing;
    }
    let id = hex::encode(rand::random::<[u8; 16]>());
    let written = std::fs::create_dir_all(directory)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            futo_notes_core::files::vault_fs::write_atomic_local(
                directory,
                DEVICE_ID_FILE,
                id.as_bytes(),
            )
            .map_err(|error| error.to_string())
        });
    if let Err(error) = written {
        futo_notes_core::log_to_stderr!("[device] could not keep the device id: {error}");
    }
    id
}

fn is_device_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Names this computer for every later sign-in. Called from `setup`.
pub(crate) fn install(app: &AppHandle) {
    let id = match data_dir(app) {
        Ok(directory) => device_id(&directory),
        Err(error) => {
            futo_notes_core::log_to_stderr!("[device] no app data dir: {error}");
            String::new()
        }
    };
    futo_notes_sync::set_device_identity(&computer_name(), &id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir() -> PathBuf {
        static SEQUENCE: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!(
            "futo-notes-device-id-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn the_id_is_made_once_and_kept() {
        let directory = temp_dir();
        let first = device_id(&directory);
        let second = device_id(&directory);
        let on_disk = std::fs::read_to_string(directory.join(DEVICE_ID_FILE)).unwrap();
        std::fs::remove_dir_all(&directory).unwrap();

        assert!(is_device_id(&first));
        assert_eq!(first, second);
        assert_eq!(on_disk, first);
    }

    #[test]
    fn a_malformed_id_file_is_replaced() {
        let directory = temp_dir();
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(DEVICE_ID_FILE), "not an id").unwrap();

        let id = device_id(&directory);
        let on_disk = std::fs::read_to_string(directory.join(DEVICE_ID_FILE)).unwrap();
        std::fs::remove_dir_all(&directory).unwrap();

        assert!(is_device_id(&id));
        assert_eq!(on_disk, id);
    }

    #[test]
    fn a_computer_always_has_a_name() {
        assert!(!computer_name().trim().is_empty());
    }
}
