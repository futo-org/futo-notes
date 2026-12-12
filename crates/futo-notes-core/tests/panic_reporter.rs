//! The panic hook is process-global, so it is exercised in its own test binary
//! where no other test's expected panic can trip it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use futo_notes_core::panic_reporter::{install, PanicReportIdentity};

fn identity(app_version: &str) -> PanicReportIdentity {
    PanicReportIdentity {
        app_version: app_version.into(),
        platform: "ios-native".into(),
        device_info: "iPhone | iOS 26".into(),
        session_id: Some("session-1".into()),
    }
}

fn reports(dir: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            serde_json::from_str(&text).unwrap()
        })
        .collect()
}

#[test]
fn a_recovered_panic_is_reported_once_per_location_and_chains_the_previous_hook() {
    let vault = tempfile::tempdir().unwrap();
    let crashlogs = vault.path().join(".crashlogs");
    let previous_hook_calls = Arc::new(AtomicUsize::new(0));
    let counter = previous_hook_calls.clone();
    std::panic::set_hook(Box::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));

    install(crashlogs.clone(), identity("1.2.3"));
    install(vault.path().join("ignored"), identity("9.9.9"));

    // A failed write must not consume this location's once-per-session report.
    std::fs::write(&crashlogs, b"not a directory").unwrap();
    let retry_panic = || panic!("retry after storage returns");
    assert!(std::panic::catch_unwind(retry_panic).is_err());
    std::fs::remove_file(&crashlogs).unwrap();
    assert!(std::panic::catch_unwind(retry_panic).is_err());

    for _ in 0..3 {
        assert!(std::panic::catch_unwind(|| panic!("repeated fault")).is_err());
    }
    assert!(std::panic::catch_unwind(|| panic!("other fault {}", 7)).is_err());
    // Back to the default hook, so a failed assertion below prints.
    drop(std::panic::take_hook());

    assert_eq!(previous_hook_calls.load(Ordering::SeqCst), 6);
    assert!(!vault.path().join("ignored").exists());
    let found = reports(&crashlogs);
    let mut messages: Vec<&str> = found
        .iter()
        .map(|report| {
            report["error"]
                .as_str()
                .unwrap()
                .rsplit(": ")
                .next()
                .unwrap()
        })
        .collect();
    messages.sort();
    assert_eq!(
        messages,
        [
            "other fault 7",
            "repeated fault",
            "retry after storage returns"
        ]
    );
    for report in &found {
        assert_eq!(report["type"], "rust_panic");
        assert_eq!(report["app_version"], "1.2.3");
        assert_eq!(report["platform"], "ios-native");
        assert_eq!(report["session_id"], "session-1");
        // Location::file() uses the host's separator (backslashes on Windows).
        assert!(report["error"]
            .as_str()
            .unwrap()
            .replace('\\', "/")
            .contains("tests/panic_reporter.rs:"));
    }
}
