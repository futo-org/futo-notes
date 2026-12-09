use serde_json::{json, Value};

use super::{scrub_crash_report, CrashReportScrubContext};

fn context() -> CrashReportScrubContext {
    CrashReportScrubContext {
        vault_root: "/Users/mason/Documents/My Notés".into(),
        home_directory: Some("/Users/mason".into()),
        os_username: Some("mason".into()),
        note_ids: vec![
            "grocery list".into(),
            "Work/Ideas/größe plan".into(),
            "error".into(),
        ],
        folder_paths: vec!["Work".into(), "Work/Ideas".into()],
        ..CrashReportScrubContext::default()
    }
}

fn scrub(report: Value, context: &CrashReportScrubContext) -> Value {
    let scrubbed = scrub_crash_report(&report.to_string(), context).expect("an object scrubs");
    let again = scrub_crash_report(&scrubbed, context).unwrap();
    assert_eq!(scrubbed, again, "scrubbing is idempotent");
    serde_json::from_str(&scrubbed).unwrap()
}

fn scrub_error(error: &str, context: &CrashReportScrubContext) -> String {
    scrub(json!({ "error": error }), context)["error"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_known_note_path_with_spaces_and_non_ascii_keeps_only_its_shape() {
    let context = context();
    assert_eq!(
        scrub_error(
            "Failed to read /Users/mason/Documents/My Notés/grocery list.md: No such file (os error 2)",
            &context
        ),
        "Failed to read <vault>/<note>.md: No such file (os error 2)"
    );
    assert_eq!(
        scrub_error(
            "open \"/Users/mason/Documents/My Notés/Work/Ideas/größe plan.md\"",
            &context
        ),
        "open \"<vault>/<folder>/<folder>/<note>.md\""
    );
    assert_eq!(
        scrub_error(
            "cannot list /Users/mason/Documents/My Notés/Work/Ideas: busy",
            &context
        ),
        "cannot list <vault>/<folder>/<folder>: busy"
    );
}

#[test]
fn an_unknown_path_over_consumes_to_its_last_note_or_extension() {
    let context = context();
    assert_eq!(
        scrub_error(
            "read /Users/mason/Documents/My Notés/Secret Plans/new idea.md: denied",
            &context
        ),
        "read <vault>/<folder>/<note>.md: denied"
    );
    assert_eq!(
        scrub_error(
            "decode /Users/mason/Documents/My Notés/Trip/photo 1.PNG failed",
            &context
        ),
        "decode <vault>/<folder>/<file>.PNG failed"
    );
    // No extension at all: everything to the end of the line is taken.
    assert_eq!(
        scrub_error(
            "stat /Users/mason/Documents/My Notés/Private thing: gone\nnext line",
            &context
        ),
        "stat <vault>/<file>\nnext line"
    );
    // Two paths on one line end at the second root, not past it.
    assert_eq!(
        scrub_error(
            "rename /Users/mason/Documents/My Notés/a b.md -> /Users/mason/Documents/My Notés/c d.md",
            &context
        ),
        "rename <vault>/<note>.md -> <vault>/<note>.md"
    );
}

#[test]
fn a_windows_vault_matches_either_separator_any_case_and_escaped() {
    let context = CrashReportScrubContext {
        vault_root: r"C:\Users\Mason\Notes".into(),
        home_directory: Some(r"C:\Users\Mason".into()),
        os_username: Some("Mason".into()),
        note_ids: vec!["Work/grocery list".into()],
        folder_paths: vec!["Work".into()],
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error(
            r"open c:\users\mason\notes\Work\grocery list.md: denied",
            &context
        ),
        r"open <vault>\<folder>\<note>.md: denied"
    );
    assert_eq!(
        scrub_error(
            r#"Os error at "C:\\Users\\Mason\\Notes\\Work\\grocery list.md""#,
            &context
        ),
        r#"Os error at "<vault>\\<folder>\\<note>.md""#
    );
    assert_eq!(
        scrub_error(r"C:\Users\Mason\AppData\Local\app.log", &context),
        r"<home>\AppData\Local\app.log"
    );
}

#[test]
fn every_spelling_of_the_vault_and_home_is_scrubbed() {
    // iOS: the app holds `/var/mobile/…`, an OS error may say `/private/var/…`.
    // The home rule must not claim a vault spelling first.
    let context = CrashReportScrubContext {
        vault_root: "/var/mobile/Documents".into(),
        vault_root_aliases: vec!["/private/var/mobile/Documents".into()],
        home_directory: Some("/var/mobile".into()),
        home_directory_aliases: vec!["/private/var/mobile".into()],
        ..context()
    };
    assert_eq!(
        scrub_error(
            "open /private/var/mobile/Documents/grocery list.md, /var/mobile/Documents/grocery list.md, /private/var/mobile/Library/x",
            &context
        ),
        "open <vault>/<note>.md, <vault>/<note>.md, <home>/Library/x"
    );
}

#[test]
fn a_percent_encoded_vault_url_is_scrubbed() {
    assert_eq!(
        scrub_error(
            "fetch file:///Users/mason/Documents/My%20Not%C3%A9s/grocery%20list.md failed",
            &context()
        ),
        "fetch file://<vault>/<note>.md failed"
    );
}

#[test]
fn home_and_a_username_segment_are_replaced_but_a_bare_username_is_not() {
    let context = CrashReportScrubContext {
        vault_root: "/data/notes".into(),
        home_directory: Some("/home/user".into()),
        os_username: Some("user".into()),
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error(
            "the user cancelled; config at /home/user/.config/app.json",
            &context
        ),
        "the user cancelled; config at <home>/.config/app.json"
    );
    assert_eq!(
        scrub_error(
            "mounted /mnt/user/disk and /mnt/users/x and /var/user",
            &context
        ),
        "mounted /mnt/<username>/disk and /mnt/users/x and /var/<username>"
    );
    // A vault under home is the vault, not a home path.
    let context = super::CrashReportScrubContext {
        vault_root: "/home/user/notes".into(),
        ..context
    };
    assert_eq!(
        scrub_error("/home/user/notes/a.md", &context),
        "<vault>/<note>.md"
    );
}

#[test]
fn degenerate_roots_disable_their_rule() {
    let context = CrashReportScrubContext {
        vault_root: String::new(),
        home_directory: Some("/".into()),
        os_username: Some(String::new()),
        ..CrashReportScrubContext::default()
    };
    assert_eq!(scrub_error("/a/b.md failed", &context), "/a/b.md failed");
    let context = CrashReportScrubContext {
        vault_root: "/x/notes".into(),
        ..context
    };
    assert_eq!(
        scrub_error("/x/notes-backup/a.md and /x/notes", &context),
        "/x/notes-backup/a.md and <vault>"
    );
}

#[test]
fn bare_names_are_replaced_only_when_distinctive_and_only_in_messages() {
    let context = context();
    let report = scrub(
        json!({
            "error": "error: could not save grocery list or größe plan in Work",
            "device_info": "grocery list",
        }),
        &context,
    );
    // `error` and `Work` are plain words: a note or folder so named stays.
    assert_eq!(
        report["error"],
        "error: could not save <note> or <note> in Work"
    );
    assert_eq!(report["device_info"], "grocery list");
    assert_eq!(
        scrub_error("my grocery listing", &context),
        "my grocery listing"
    );
}

#[test]
fn route_hides_the_note_id_only() {
    let route = |route: &str| scrub(json!({ "route": route }), &context())["route"].clone();
    assert_eq!(route("/note/Work%2Fgrocery%20list"), "/note/<note>");
    assert_eq!(route("/note/new"), "/note/new");
    assert_eq!(route("/note/newsletter"), "/note/<note>");
    assert_eq!(route("/"), "/");
}

#[test]
fn the_android_stack_repeats_the_scrubbed_message() {
    let message = "java.io.FileNotFoundException: /Users/mason/Documents/My Notés/grocery list.md (Permission denied)";
    let report = scrub(
        json!({
            "message": message,
            "error": message,
            "stack": format!("{message}\n\tat java.io.FileInputStream.open(Native Method)"),
        }),
        &context(),
    );
    let scrubbed = "java.io.FileNotFoundException: <vault>/<note>.md (Permission denied)";
    assert_eq!(report["message"], scrubbed);
    assert_eq!(report["error"], scrubbed);
    assert_eq!(
        report["stack"],
        format!("{scrubbed}\n\tat java.io.FileInputStream.open(Native Method)")
    );
}

#[test]
fn a_bare_name_in_the_message_is_scrubbed_where_the_stack_repeats_it() {
    let report = scrub(
        json!({
            "error": "cannot open größe plan",
            "stack": "Error: cannot open größe plan\n    at open (app.js:1:2)",
        }),
        &context(),
    );
    assert_eq!(
        report["stack"],
        "Error: cannot open <note>\n    at open (app.js:1:2)"
    );
}

#[test]
fn user_typed_fields_and_unknown_fields_survive() {
    let report = scrub(
        json!({
            "user_description": "I was editing /Users/mason/Documents/My Notés/grocery list.md",
            "user_note": "grocery list",
            "extra": { "paths": ["/Users/mason/Documents/My Notés/x.md"] },
            "app_version": "1.2.3",
            "count": 3,
        }),
        &context(),
    );
    assert_eq!(
        report["user_description"],
        "I was editing /Users/mason/Documents/My Notés/grocery list.md"
    );
    assert_eq!(report["user_note"], "grocery list");
    assert_eq!(report["extra"]["paths"][0], "<vault>/<note>.md");
    assert_eq!(report["app_version"], "1.2.3");
    assert_eq!(report["count"], 3);
}

#[test]
fn anything_but_a_json_object_is_refused() {
    for input in ["", "not json", "[1,2]", "\"text\"", "null", "{\"error\": "] {
        assert_eq!(scrub_crash_report(input, &context()), None, "{input}");
    }
}

#[test]
fn a_folder_prefix_never_cuts_a_longer_path_short() {
    let context = CrashReportScrubContext {
        vault_root: "/v".into(),
        folder_paths: vec!["Work".into(), "Work Stuff".into()],
        ..CrashReportScrubContext::default()
    };
    // `Work Stuff` is known but has more path after it; `Work` must not win.
    assert_eq!(
        scrub_error("load /v/Work Stuff/photo.png failed", &context),
        "load <vault>/<folder>/<file>.png failed"
    );
    // `Work Archive` was renamed away since the crash: not in the list.
    assert_eq!(
        scrub_error("load /v/Work Archive/old plan.md failed", &context),
        "load <vault>/<folder>/<note>.md failed"
    );
}

#[test]
fn an_apostrophe_in_a_single_quoted_title_does_not_end_the_path() {
    let mut context = context();
    assert_eq!(
        scrub_error(
            "open '/Users/mason/Documents/My Notés/Mom's recipes.md' failed",
            &context
        ),
        "open '<vault>/<note>.md' failed"
    );
    context.note_ids.push("Mom's recipes".into());
    assert_eq!(
        scrub_error(
            "open '/Users/mason/Documents/My Notés/Mom's recipes.md' failed",
            &context
        ),
        "open '<vault>/<note>.md' failed"
    );
}

#[test]
fn a_tauri_asset_url_of_a_vault_file_is_scrubbed() {
    assert_eq!(
        scrub_error(
            "load asset://localhost/%2FUsers%2Fmason%2FDocuments%2FMy%20Not%C3%A9s%2FWork%2Fphoto.png failed",
            &context()
        ),
        "load asset://localhost/<vault>/<folder>/<file>.png failed"
    );
}

#[test]
fn an_unquoted_note_path_with_a_backtick_in_its_title_is_hidden_whole() {
    let context = CrashReportScrubContext {
        vault_root: "/v".into(),
        note_ids: vec!["plan `secret` budget".into()],
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error("cannot read /v/plan `secret` budget.md: denied", &context),
        "cannot read <vault>/<note>.md: denied"
    );
    // The same path an unknown note would have.
    assert_eq!(
        scrub_error("cannot read /v/other `hidden` plan.md: denied", &context),
        "cannot read <vault>/<note>.md: denied"
    );
}

#[test]
fn a_standard_file_url_with_literal_parentheses_is_scrubbed() {
    // `encodeURI`, the `url` crate and WebKit leave `(` and `)` unescaped.
    let context = CrashReportScrubContext {
        vault_root: "/Users/mason/Notes (Private)".into(),
        note_ids: vec!["Clients (Private)/Payroll".into()],
        folder_paths: vec!["Clients (Private)".into()],
        ..CrashReportScrubContext::default()
    };
    for url in [
        "file:///Users/mason/Notes%20(Private)/Clients%20(Private)/Payroll.md",
        "file:///Users/mason/Notes%20%28Private%29/Clients%20%28Private%29/Payroll.md",
        "file:///Users/mason/Notes%20(Private)/Clients%20(Private)",
    ] {
        let scrubbed = scrub_error(&format!("fetch {url} failed"), &context);
        assert!(
            !scrubbed.contains("Private") && !scrubbed.contains("Payroll"),
            "{url} -> {scrubbed}"
        );
        assert!(scrubbed.contains("<vault>"), "{url} -> {scrubbed}");
    }
    assert_eq!(
        scrub_error(
            "fetch file:///Users/mason/Notes%20(Private)/Clients%20(Private)/Payroll.md failed",
            &context
        ),
        "fetch file://<vault>/<folder>/<note>.md failed"
    );
}

#[test]
fn a_known_folder_name_that_starts_a_longer_file_name_does_not_cut_it_short() {
    let context = CrashReportScrubContext {
        vault_root: "/vault".into(),
        folder_paths: vec!["Work".into()],
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error(r#"open "/vault/Work Confidential.png" failed"#, &context),
        r#"open "<vault>/<file>.png" failed"#
    );
    assert_eq!(
        scrub_error("open /vault/Work Confidential.png failed", &context),
        "open <vault>/<file>.png failed"
    );
    assert_eq!(
        scrub_error(r#"open "/vault/Work(2) Confidential" failed"#, &context),
        r#"open "<vault>/<file>" failed"#
    );
    // The folder itself, then punctuation, is still just the folder.
    assert_eq!(
        scrub_error("cannot list /vault/Work: busy", &context),
        "cannot list <vault>/<folder>: busy"
    );
    assert_eq!(
        scrub_error(r#"cannot list "/vault/Work""#, &context),
        r#"cannot list "<vault>/<folder>""#
    );
}

#[test]
fn a_known_folder_does_not_cut_a_percent_encoded_longer_name_short() {
    let context = CrashReportScrubContext {
        vault_root: "/vault".into(),
        folder_paths: vec!["Work".into()],
        ..CrashReportScrubContext::default()
    };
    assert_eq!(
        scrub_error(
            "fetch file:///vault/Work%20Confidential.png failed",
            &context
        ),
        "fetch file://<vault>/<file>.png failed"
    );
}

/// Android's recorded-exit report: numbers and an empty stack, nothing to hide.
#[test]
fn a_reason_only_exit_report_passes_through_whole() {
    let report = json!({
        "type": "native_crash",
        "exit_reason": "native crash",
        "exit_status": 11,
        "exit_importance": 100,
        "error": "Android ended the app: native crash (status 11, importance 100)",
        "stack": "",
        "session_id": "session-1",
    });
    assert_eq!(scrub(report.clone(), &context()), report);
}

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
