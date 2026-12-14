//! Rust panic reporter — writes a crash-report JSON into the vault's
//! `.crashlogs/` folder, which every client's next-launch scan reads. It sees
//! panics the shells cannot: on desktop the process unwinds before the JS
//! handler runs, and on mobile UniFFI turns a panic into a thrown error.
//!
//! The hook runs for every panic, including one that `catch_unwind` (UniFFI)
//! then recovers from, so a report says a panic happened, never that the app
//! died. A location that panics again in the same process is not reported again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// The fields a client stamps on every panic report.
#[derive(Debug, Clone)]
pub struct PanicReportIdentity {
    pub app_version: String,
    /// The collector's platform name, such as `tauri-rust` or `ios-native`.
    pub platform: String,
    pub device_info: String,
    /// The client's per-launch session id, when it has one.
    pub session_id: Option<String>,
}

struct PanicReporter {
    crashlog_dir: PathBuf,
    identity: PanicReportIdentity,
    reported_locations: Mutex<HashSet<String>>,
}

/// Resolved at install. The hook must not reach into app state from the panic
/// path (it may already be poisoned by the time the hook runs).
static INSTALL_PANIC_REPORTER: Once = Once::new();

/// Install the panic hook, chained to the previous one. Install-once: a later
/// call keeps the first folder and identity.
pub fn install(crashlog_dir: PathBuf, identity: PanicReportIdentity) {
    INSTALL_PANIC_REPORTER.call_once(move || {
        let reporter = PanicReporter {
            crashlog_dir,
            identity,
            reported_locations: Mutex::new(HashSet::new()),
        };
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            write_report(&reporter, info);
            previous(info);
        }));
    });
}

fn write_report(reporter: &PanicReporter, info: &std::panic::PanicHookInfo<'_>) {
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown".to_string());
    // The count of reported locations keeps two panics in one millisecond
    // from sharing a filename.
    let Ok(mut reported) = reporter.reported_locations.lock() else {
        return;
    };
    if reported.contains(&location) {
        return;
    }
    let report_number = reported.len() + 1;
    if !ensure_crashlog_dir(&reporter.crashlog_dir) {
        return;
    }

    let message = if let Some(s) = info.payload().downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    };
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| String::new());
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    let report = build_report_json(
        &reporter.identity,
        &message,
        &location,
        &backtrace,
        &timestamp,
    );
    let filename = format!("crash-{ts_ms}-rust-panic-{report_number}.json");
    let report_path = reporter.crashlog_dir.join(filename);
    if std::fs::write(
        &report_path,
        serde_json::to_string(&report).unwrap_or_default(),
    )
    .is_ok()
    {
        reported.insert(location);
    } else {
        // A partial write must not leave a permanently unreadable pending report.
        let _ = std::fs::remove_file(report_path);
    }
}

/// Creates `.crashlogs` but never the vault around it: a vault that has gone
/// missing gets no report rather than being recreated as an empty folder.
fn ensure_crashlog_dir(dir: &Path) -> bool {
    std::fs::create_dir(dir).is_ok() || dir.is_dir()
}

/// The desktop `CrashReport` shape (`src/features/system/crashHandler.ts`), so
/// every client's scan and the collector read it without schema branching.
fn build_report_json(
    identity: &PanicReportIdentity,
    message: &str,
    location: &str,
    backtrace: &str,
    timestamp: &str,
) -> serde_json::Value {
    let mut report = serde_json::json!({
        "error": format!("Rust panic at {location}: {message}"),
        "stack": backtrace,
        "app_version": identity.app_version,
        "platform": identity.platform,
        "device_info": identity.device_info,
        "timestamp": timestamp,
        "type": "rust_panic",
        "route": "/",
    });
    if let Some(session_id) = &identity.session_id {
        report["session_id"] = session_id.clone().into();
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(session_id: Option<&str>) -> PanicReportIdentity {
        PanicReportIdentity {
            app_version: "1.2.3".into(),
            platform: "tauri-rust".into(),
            device_info: "macos aarch64".into(),
            session_id: session_id.map(str::to_owned),
        }
    }

    #[test]
    fn report_json_matches_crash_report_interface() {
        let report = build_report_json(
            &identity(None),
            "something went wrong",
            "src/foo.rs:10:5",
            "fake backtrace",
            "2026-05-11T20:00:00Z",
        );
        assert_eq!(
            report["error"],
            "Rust panic at src/foo.rs:10:5: something went wrong"
        );
        assert_eq!(report["stack"], "fake backtrace");
        assert_eq!(report["type"], "rust_panic");
        assert_eq!(report["timestamp"], "2026-05-11T20:00:00Z");
        assert_eq!(report["app_version"], "1.2.3");
        assert_eq!(report["platform"], "tauri-rust");
        assert_eq!(report["device_info"], "macos aarch64");
        assert!(report.get("session_id").is_none());
    }

    #[test]
    fn a_mobile_report_carries_the_session_id() {
        let report = build_report_json(&identity(Some("abc")), "m", "l", "b", "t");
        assert_eq!(report["session_id"], "abc");
    }

    /// `.crashlogs` lives inside the vault; `create_dir_all` recreated a custom
    /// vault that had gone missing (an unmounted drive) as an empty folder,
    /// which `vault_status` then reported available.
    #[test]
    fn a_crash_never_recreates_a_missing_vault() {
        let parent = tempfile::tempdir().unwrap();
        let vault = parent.path().join("vault");

        assert!(!ensure_crashlog_dir(&vault.join(".crashlogs")));
        assert!(!vault.exists(), "the missing vault must stay missing");

        std::fs::create_dir_all(&vault).unwrap();
        assert!(ensure_crashlog_dir(&vault.join(".crashlogs")));
        assert!(
            ensure_crashlog_dir(&vault.join(".crashlogs")),
            "an existing dir is fine"
        );
        assert!(vault.join(".crashlogs").is_dir());
    }
}
