use serde_json::json;

use super::tests::{context, scrub, scrub_error};
use super::CrashReportScrubContext;

#[test]
fn a_vault_spelled_through_a_fixed_os_link_is_scrubbed() {
    // Android: `/sdcard`, `/storage/self/primary` and `/mnt/sdcard` all lead
    // to the app's `/storage/emulated/0`; app-private storage is reachable as
    // `/data/user/0/<pkg>` and `/data/data/<pkg>`. Apple: `/var` and `/tmp`
    // are links into `/private`. The OS can spell a path either way round.
    let android = "/storage/emulated/0/Android/data/com.futo.notes.dev/files/futo-notes";
    for (vault_root, written, expected) in [
        (
            android,
            "/sdcard/Android/data/com.futo.notes.dev/files/futo-notes",
            "<vault>",
        ),
        (
            android,
            "/storage/self/primary/Android/data/com.futo.notes.dev/files/futo-notes",
            "<vault>",
        ),
        (
            android,
            "/mnt/sdcard/Android/data/com.futo.notes.dev/files/futo-notes",
            "<vault>",
        ),
        (
            "/sdcard/Documents/FUTO Notes",
            "/storage/emulated/0/Documents/FUTO Notes",
            "<vault>",
        ),
        (
            "/data/user/0/com.futo.notes/files/futo-notes",
            "/data/data/com.futo.notes/files/futo-notes",
            "<vault>",
        ),
        (
            "/data/data/com.futo.notes/files/futo-notes",
            "/data/user/0/com.futo.notes/files/futo-notes",
            "<vault>",
        ),
        (
            "/private/var/mobile/Documents",
            "/var/mobile/Documents",
            "<vault>",
        ),
        ("/tmp/notes", "/private/tmp/notes", "<vault>"),
        ("/private/tmp/notes", "/tmp/notes", "<vault>"),
        // Only whole path segments are links, and a secondary Android user's
        // private storage is not `/data/data`.
        ("/sdcard/notes", "/sdcardx/notes", "/sdcardx/notes"),
        (
            "/var/notes",
            "/private/variable/notes",
            "/private/variable/notes",
        ),
        (
            "/data/user/10/com.futo.notes/files/futo-notes",
            "/data/data/com.futo.notes/files/futo-notes",
            "/data/data/com.futo.notes/files/futo-notes",
        ),
    ] {
        let context = CrashReportScrubContext {
            vault_root: vault_root.into(),
            ..context()
        };
        let written = format!("open {written}/Work/Ideas/größe plan.md failed");
        let expected = if expected == "<vault>" {
            "open <vault>/<folder>/<folder>/<note>.md failed".to_owned()
        } else {
            format!("open {expected}/Work/Ideas/<note>.md failed")
        };
        assert_eq!(scrub_error(&written, &context), expected, "{vault_root}");
    }
}

#[test]
fn an_ios_container_path_from_an_earlier_install_is_scrubbed() {
    // iOS may move an app's data container to a new id on update; a report
    // written before the update names the old one.
    let container = "/var/mobile/Containers/Data/Application/0F3C2A1B-6E5D-4C3B-9A8F-7E6D5C4B3A21";
    let earlier =
        "/private/var/mobile/Containers/Data/Application/A1B2C3D4-E5F6-4A7B-8C9D-0E1F2A3B4C5D";
    let context = CrashReportScrubContext {
        vault_root: format!("{container}/Documents/futo-notes"),
        home_directory: Some(container.into()),
        os_username: Some("mobile".into()),
        ..context()
    };
    let report = scrub(
        json!({
            "error": "Fatal error: 'try!' expression unexpectedly raised an error",
            "stack": format!(
                "NSFilePath={earlier}/Documents/futo-notes/Work/grocery list.md\n\
                 cache {earlier}/Library/Caches/index"
            ),
        }),
        &context,
    );
    assert_eq!(
        report["stack"],
        "NSFilePath=<vault>/<folder>/<note>.md\ncache <home>/Library/Caches/index"
    );
}

#[test]
fn a_windows_verbatim_vault_path_is_scrubbed() {
    let context = CrashReportScrubContext {
        vault_root: r"C:\Users\Mason\Notes".into(),
        note_ids: vec!["Work/grocery list".into()],
        folder_paths: vec!["Work".into()],
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error(
            r"open \\?\C:\Users\Mason\Notes\Work\grocery list.md and c:/users/mason/notes/Work/grocery list.md",
            &context
        ),
        r"open \\?\<vault>\<folder>\<note>.md and <vault>/<folder>/<note>.md"
    );
}

#[test]
fn a_bare_name_in_a_nested_cause_of_the_stack_is_scrubbed() {
    let report = scrub(
        json!({
            "error": "java.lang.IllegalStateException: could not save the note",
            "stack": "java.lang.IllegalStateException: could not save the note\n\
                      \tat com.futo.notes.Probe.save(Probe.kt:4)\n\
                      Caused by: java.lang.IllegalArgumentException: a note named grocery list already exists\n\
                      \tat com.futo.notes.Probe.cause(Probe.kt:9)",
        }),
        &context(),
    );
    assert_eq!(
        report["stack"],
        "java.lang.IllegalStateException: could not save the note\n\
         \tat com.futo.notes.Probe.save(Probe.kt:4)\n\
         Caused by: java.lang.IllegalArgumentException: a note named <note> already exists\n\
         \tat com.futo.notes.Probe.cause(Probe.kt:9)"
    );
}
