//! Rust panic reporter — writes a CrashReport-shaped JSON to the same
//! `.crashlogs/` dir the JS reporter scans on next launch. Lets us catch
//! Tauri-side panics that `window.onerror` can't see because the JS
//! handler never gets a chance to run before the process unwinds.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Resolved at startup once we know the notes root. The hook must not
/// touch Tauri's AppHandle from the panic path (it may already be
/// poisoned by the time we run).
static CRASHLOG_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn install(crashlog_dir: PathBuf) {
    if CRASHLOG_DIR.set(crashlog_dir).is_err() {
        return;
    }
    // One id per process, like the JS reporter's per-launch `sessionId`. A
    // resent report keeps it, which is how the collector stores it only once.
    let session_id = format!("{:032x}", rand::random::<u128>());
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_report(info, &session_id);
        prev(info);
    }));
}

fn write_report(info: &std::panic::PanicHookInfo<'_>, session_id: &str) {
    let Some(dir) = CRASHLOG_DIR.get() else {
        return;
    };
    if !ensure_crashlog_dir(dir) {
        return;
    }

    let msg = if let Some(s) = info.payload().downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    };
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown".to_string());
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| String::new());
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    let report = build_report_json(&msg, &location, &backtrace, &timestamp, session_id);
    let filename = format!("crash-{ts_ms}-rust-panic.json");
    let _ = std::fs::write(
        dir.join(filename),
        serde_json::to_string(&report).unwrap_or_default(),
    );
}

/// Creates `.crashlogs` but never the vault around it: a vault that has gone
/// missing gets no report rather than being recreated as an empty folder.
fn ensure_crashlog_dir(dir: &Path) -> bool {
    std::fs::create_dir(dir).is_ok() || dir.is_dir()
}

/// Shape the JSON to match the JS `CrashReport` interface so the existing
/// reporter picks it up on next launch without any schema branching.
fn build_report_json(
    msg: &str,
    location: &str,
    backtrace: &str,
    timestamp: &str,
    session_id: &str,
) -> serde_json::Value {
    serde_json::json!({
        "error": format!("Rust panic at {location}: {msg}"),
        "stack": backtrace,
        "app_version": env!("CARGO_PKG_VERSION"),
        "platform": "tauri-rust",
        "device_info": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "timestamp": timestamp,
        "type": "rust_panic",
        "route": "/",
        "session_id": session_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_json_matches_crash_report_interface() {
        let report = build_report_json(
            "something went wrong",
            "src/foo.rs:10:5",
            "fake backtrace",
            "2026-05-11T20:00:00Z",
            "0d1c0bf9",
        );
        assert!(report["error"]
            .as_str()
            .unwrap()
            .contains("src/foo.rs:10:5"));
        assert!(report["error"]
            .as_str()
            .unwrap()
            .contains("something went wrong"));
        assert_eq!(report["stack"].as_str().unwrap(), "fake backtrace");
        assert_eq!(report["type"].as_str().unwrap(), "rust_panic");
        assert_eq!(
            report["timestamp"].as_str().unwrap(),
            "2026-05-11T20:00:00Z"
        );
        assert!(!report["app_version"].as_str().unwrap().is_empty());
        assert!(!report["platform"].as_str().unwrap().is_empty());
        assert!(!report["device_info"].as_str().unwrap().is_empty());
        assert_eq!(report["session_id"].as_str().unwrap(), "0d1c0bf9");
    }

    /// `.crashlogs` lives inside the vault; `create_dir_all` recreated a custom
    /// vault that had gone missing (an unmounted drive) as an empty folder,
    /// which `vault_status` then reported available.
    #[test]
    fn a_crash_never_recreates_a_missing_vault() {
        let vault = std::env::temp_dir().join(format!("futo-panic-vault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);

        assert!(!ensure_crashlog_dir(&vault.join(".crashlogs")));
        assert!(!vault.exists(), "the missing vault must stay missing");

        std::fs::create_dir_all(&vault).unwrap();
        assert!(ensure_crashlog_dir(&vault.join(".crashlogs")));
        assert!(
            ensure_crashlog_dir(&vault.join(".crashlogs")),
            "an existing dir is fine"
        );
        assert!(vault.join(".crashlogs").is_dir());
        std::fs::remove_dir_all(&vault).unwrap();
    }

    #[test]
    fn install_is_idempotent_and_keeps_the_first_dir() {
        let temp = std::env::temp_dir().join(format!("futo-panic-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        install(temp.clone());
        install(temp.join("ignored"));
        assert_eq!(CRASHLOG_DIR.get(), Some(&temp));
        let _ = std::fs::remove_dir_all(&temp);
    }
}
