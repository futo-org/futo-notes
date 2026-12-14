use std::path::PathBuf;

use futo_notes_core::panic_reporter::{install, PanicReportIdentity};

/// Install the shared Rust panic hook (`futo_notes_core::panic_reporter`):
/// every Rust panic, including one UniFFI recovers into a thrown error, writes
/// a `rust_panic` report into `crashlog_dir`. Install-once.
#[uniffi::export]
pub fn install_rust_panic_reporter(
    crashlog_dir: String,
    app_version: String,
    platform: String,
    device_info: String,
    session_id: String,
) {
    install(
        PathBuf::from(crashlog_dir),
        PanicReportIdentity {
            app_version,
            platform,
            device_info,
            session_id: Some(session_id),
        },
    );
}
