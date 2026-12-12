//! The exported install reaches the shared hook: a panic UniFFI would recover
//! from still lands a report with the shell's identity. Its own binary, since
//! the hook is process-global.

use futo_notes_ffi::install_rust_panic_reporter;

mod support;

use support::{path_string, TempTree};

#[test]
fn a_recovered_panic_lands_a_report_with_the_shell_identity() {
    let vault = TempTree::new();
    std::fs::create_dir_all(vault.path("")).unwrap();
    let crashlogs = vault.path(".crashlogs");
    install_rust_panic_reporter(
        path_string(&crashlogs),
        "2.0.0".into(),
        "android-native".into(),
        "Pixel | Android 16".into(),
        "session-1".into(),
    );

    assert!(std::panic::catch_unwind(|| panic!("ffi fault")).is_err());

    let reports: Vec<serde_json::Value> = std::fs::read_dir(&crashlogs)
        .unwrap()
        .map(|entry| {
            serde_json::from_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap()).unwrap()
        })
        .collect();
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert!(report["error"].as_str().unwrap().ends_with(": ffi fault"));
    assert_eq!(report["type"], "rust_panic");
    assert_eq!(report["app_version"], "2.0.0");
    assert_eq!(report["platform"], "android-native");
    assert_eq!(report["device_info"], "Pixel | Android 16");
    assert_eq!(report["session_id"], "session-1");
}
