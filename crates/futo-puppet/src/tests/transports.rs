use super::*;

#[test]
fn forward_script_quotes_command_and_args_as_js_literals() {
    assert_eq!(
        forward_script("do", &json!({"verb":"Select","args":{"expect":"a\"b"}})),
        r#"return window.__futoPuppet ? await window.__futoPuppet.run("do", "{\"args\":{\"expect\":\"a\\\"b\"},\"verb\":\"Select\"}") : null"#
    );
    // The bridge returns a script's value only when it starts with `return` or looks like one
    // expression; a `;` anywhere in the text makes it look like statements, and the answer null.
    assert!(forward_script("clipboard", &json!({"text": "int x = 1;"})).starts_with("return "));
}

#[test]
fn forwarded_replies_split_into_status_and_body() {
    let reply = parse_forwarded(&json!(
        r#"{"status":409,"body":{"ok":false,"error":"moved"}}"#
    ))
    .unwrap();
    assert_eq!(
        (reply.status, reply.body["error"].as_str()),
        (409, Some("moved"))
    );
    assert_eq!(parse_forwarded(&Value::Null).unwrap().status, 503);
    assert!(parse_forwarded(&json!(7)).is_err());
}

#[test]
fn http_responses_parse_status_and_json_body() {
    let reply =
        parse_http_response(b"HTTP/1.1 409 Conflict\r\nContent-Length: 11\r\n\r\n{\"ok\":false}")
            .unwrap();
    assert_eq!((reply.status, reply.body), (409, json!({"ok": false})));
    assert!(parse_http_response(b"garbage").is_err());
}

/// The serial and device end a host port is forwarded to, from `adb forward --list`.
#[test]
fn a_forward_names_the_device_it_reaches() {
    let forwards =
        "emulator-5604 tcp:9503 localabstract:futo-puppet\nemulator-5556 tcp:9520 tcp:9430\n";
    assert_eq!(
        forward_of(forwards, 9503),
        Some(("emulator-5604", "localabstract:futo-puppet"))
    );
    assert_eq!(
        forward_of(forwards, 9520),
        Some(("emulator-5556", "tcp:9430"))
    );
    assert_eq!(forward_of(forwards, 950), None);
    assert_eq!(forward_of("", 9503), None);
}

/// A directory under the system temp dir that this test alone created: `create_dir` fails when
/// the path exists (a reused pid, an earlier run's leftovers), so a test never adopts, and then
/// deletes, a directory it did not make.
fn fresh_scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir(&dir)
        .unwrap_or_else(|e| panic!("{} already exists or cannot be made: {e}", dir.display()));
    dir
}

/// Codex round 4, finding 14: the claims test made its directory with `create_dir_all`, which
/// adopts an existing one, and then removed it with everything in it.
#[test]
fn a_test_scratch_directory_is_never_one_that_already_exists() {
    let dir = fresh_scratch("puppet-scratch-probe");
    std::fs::write(dir.join("not the test's"), "").unwrap();
    let again = std::panic::catch_unwind(|| fresh_scratch("puppet-scratch-probe"));
    let kept = dir.join("not the test's").exists();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(again.is_err(), "an existing directory was handed out again");
    assert!(kept);
}

/// A claim record that cannot be read or parsed is skipped, as on origin/main (Codex round 4,
/// finding 16): one unrelated broken record, another AVD's, never stops this worktree's own
/// claim from being read and driven.
#[test]
fn an_unreadable_claim_record_is_skipped() {
    let dir = fresh_scratch("puppet-claims");
    std::fs::write(
        dir.join("android-futo-qa-1.json"),
        r#"{"worktree":"/w","id":"emulator-5554"}"#,
    )
    .unwrap();
    std::fs::write(dir.join("android-futo-qa-2.json"), r#"{"worktree":"/w","#).unwrap();
    std::fs::write(dir.join("android-futo-qa-3.json"), "[]").unwrap();
    let read = claims_in(&dir, "android-");
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0]["name"], "futo-qa-1");
    assert!(
        claims_in(&dir, "android-").is_empty(),
        "no claims directory is no claim"
    );
}

/// A worktree holding a pool emulator and a legacy fixture drives the one its shell exported
/// (pc_5a7b1939dc6b: it took the legacy one, first by file name), and never another's device.
#[test]
fn the_exported_device_picks_among_this_worktrees_claims() {
    let root = repo_root();
    let mine = root.to_str().unwrap();
    let other = root.join("crates");
    let claims = [
        json!({"name": "futo-api30", "id": "emulator-5562", "worktree": mine}),
        json!({"name": "futo-qa-1", "id": "emulator-5554", "worktree": other.to_str().unwrap()}),
        json!({"name": "futo-qa-5", "id": "emulator-5558", "worktree": mine, "extra": true}),
        json!({"name": "futo-qa-6", "id": "emulator-5556", "worktree": mine}),
    ];
    let pick = |serial: Option<&str>, name: Option<&str>| {
        own_device(
            &claims,
            &root,
            &[serial.map(Into::into), name.map(Into::into)],
        )
    };
    let picked = |serial, name| pick(serial, name).unwrap();
    assert_eq!(picked(None, None).as_deref(), Some("emulator-5562"));
    assert_eq!(
        picked(Some("emulator-5556"), None).as_deref(),
        Some("emulator-5556")
    );
    assert_eq!(
        picked(None, Some("futo-qa-6")).as_deref(),
        Some("emulator-5556")
    );
    assert_eq!(
        picked(Some("emulator-5556"), Some("futo-qa-6")).as_deref(),
        Some("emulator-5556")
    );
    assert_eq!(
        picked(Some("emulator-5554"), None).as_deref(),
        Some("emulator-5562")
    );
    assert_eq!(
        picked(Some("emulator-5558"), None).as_deref(),
        Some("emulator-5562")
    );
    // A serial changed in a shell that still exports the other claim's AVD name names two of
    // this worktree's devices: refused, not settled by which claim file sorts first.
    let both = pick(Some("emulator-5556"), Some("futo-api30")).unwrap_err();
    assert!(
        both.contains("ANDROID_SERIAL=emulator-5556 is futo-qa-6")
            && both.contains("ANDROID_AVD_NAME=futo-api30 is emulator-5562"),
        "{both}"
    );
}

/// An app that does not answer ends the command at once, not after a timeout per read.
#[test]
fn a_silent_app_fails_the_reads_around_a_verb_instead_of_emptying_them() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let target = Target::Desktop(port);
    assert!(app::read(&target).is_err());
    assert!(menu(&target).is_err());
}

/// The macOS bridge returns dimensions beside its data URL. The real failure
/// discarded this healthy capture because the CLI expected only a string.
#[test]
fn a_structured_desktop_screenshot_is_written_as_an_artifact() {
    let (port, _) = super::gestures::fake_bridge(|_| {
        use base64::Engine;
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend_from_slice(&2400u32.to_be_bytes());
        header.extend_from_slice(&1600u32.to_be_bytes());
        let encoded = base64::engine::general_purpose::STANDARD.encode(&header);
        json!({"id": "futo-puppet", "success": true, "data": {
            "cssHeight": 800.0, "cssWidth": 1200.0,
            "dataUrl": format!("data:image/png;base64,{encoded}"),
            "imageHeight": 1600, "imageWidth": 2400
        }})
    });
    let answer = crate::screenshot::capture(&Target::Desktop(port)).unwrap();
    assert!(answer.contains("2400×1600 px"));
    let path = answer
        .strip_prefix("screenshot ")
        .unwrap()
        .split_once(" · ")
        .unwrap()
        .0;
    assert!(std::fs::read(path)
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
    std::fs::remove_file(path).unwrap();
}
