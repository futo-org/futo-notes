use super::*;

#[test]
fn background_on_desktop_is_refused() {
    let error = background(&Target::Desktop(1), &json!({})).unwrap_err();
    assert!(error.contains("phones"), "{error}");
}

#[test]
fn relaunch_on_desktop_is_refused_with_what_to_do() {
    let error = relaunch(&Target::Desktop(1)).unwrap_err();
    assert!(error.contains("just tauri-dev"), "{error}");
}

/// `am` reports on stdout: a failed start says what it printed, and an app an instrumentation
/// run uninstalled says how to put it back.
#[test]
fn a_failed_am_start_names_the_missing_app_and_its_launch_command() {
    let stdout = b"Starting: Intent { cmp=com.futo.notes.dev/com.futo.notes.MainActivity }\nError type 3\nError: Activity class {com.futo.notes.dev/com.futo.notes.MainActivity} does not exist.\n";
    let error = failure_text(stdout, b"");
    assert!(error.contains("does not exist"), "{error}");
    assert_eq!(failure_text(b"out", b" err \n"), "err");
    let message = am_start_failed("emulator-5554", &error);
    assert!(
        message.contains("ANDROID_SERIAL=emulator-5554 just android-native"),
        "{message}"
    );
    assert_eq!(
        am_start_failed("emulator-5554", "boom"),
        "adb am start: boom"
    );
}

/// A relaunch keeps a debug app on the hosted server `FUTO_HOSTED_SERVER` names.
#[test]
fn an_android_launch_carries_the_hosted_server_when_one_is_set() {
    assert_eq!(
        hosted_server_extra(Some("http://10.0.2.2:3108".into())),
        ["--es", "futo_hosted_server", "http://10.0.2.2:3108"]
    );
    assert!(hosted_server_extra(Some(" ".into())).is_empty());
    assert!(hosted_server_extra(None).is_empty());
}

/// A read the app cannot answer yet (Android's `notes` while its first-run screen has no vault)
/// prints its refusal where its line goes, and `look` reads the rest.
#[test]
fn look_prints_a_refused_notes_and_reads_on() {
    let (port, _) = super::gestures::fake_bridge(|script| {
        let (status, body) = if script.contains(r#"run("notes""#) {
            (409, json!({"ok": false, "error": "no vault yet"}))
        } else {
            (200, json!({"screen": "storage"}))
        };
        json!({"id": "futo-puppet", "success": true,
               "data": json!({"status": status, "body": body}).to_string()})
    });
    let out = look(&Target::Desktop(port)).expect("look reads on");
    assert!(
        out.contains("notes: ") && out.contains("no vault yet"),
        "{out}"
    );
}

/// A verb a row already shows is named once, with what it takes; the rest are listed in
/// full, as `actions` lists them.
#[test]
fn look_lists_the_verbs_no_row_shows_and_names_the_rest() {
    let elements = json!({ "elements": [{ "ref": "n1", "verb": "OpenSettings" }] });
    let actions = json!({ "screen": "list", "actions": [
        { "name": "OpenSettings", "schema": {} },
        { "name": "OpenNote", "schema": {
            "properties": { "noteId": { "type": "string" } }, "required": ["noteId"] } },
    ] });
    let verbs = look_verbs(&elements, &actions);
    assert!(
        verbs.starts_with("verbs no row shows:\nOpenNote"),
        "{verbs}"
    );
    assert!(!verbs.contains("screen: list"), "{verbs}");
    assert!(verbs.ends_with("verbs on rows: OpenSettings\n"), "{verbs}");
}
