//! `start_dev_log_file`, compiled into debug builds only: with `just tauri-dev --log`, this run's
//! `log_to_stderr!` lines, the webview console's `[webview]` lines among them
//! (`dev_console_log.rs`), also written to `$FUTO_NOTES_DATA_DIR/tauri-dev.log`, which
//! `just desktop-logs` reads.

use std::fs::File;

/// A new file each launch, never a truncated one: `just desktop-logs --follow` tells a relaunch
/// by it. A launch without `--log` still removes the last run's file, so `just desktop-logs`
/// never shows an older run as the latest. `VITE_DEV_LOG` carries the Vite prefix so the
/// webview's forwarding (`installDevConsoleForwarding.ts`) reads the same flag.
pub(crate) fn start_dev_log_file() {
    let Some(data_dir) = crate::vault_location::environment_data_dir() else {
        return;
    };
    let path = data_dir.join("tauri-dev.log");
    let _ = std::fs::remove_file(&path);
    if std::env::var("VITE_DEV_LOG").as_deref() != Ok("1") {
        return;
    }
    match std::fs::create_dir_all(&data_dir).and_then(|()| File::create(&path)) {
        Ok(file) => {
            futo_notes_core::copy_stderr_lines_to(file);
            futo_notes_core::log_to_stderr!("[dev-log] writing to {}", path.display());
        }
        Err(error) => {
            futo_notes_core::log_to_stderr!("[dev-log] not writing {}: {error}", path.display());
        }
    }
}
