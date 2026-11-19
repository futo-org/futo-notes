//! A paired vault without a server: `auth pair` refusals, read-only
//! refusal of writes, `status`, `logout`, and `init` forgetting a pairing.
//! Against a real server, see `pairing.rs`.

mod common;

use std::fs;

use common::Env;

const FAKE_LINK: &str = "http://127.0.0.1:9/pair/AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8#ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";

#[test]
fn auth_pair_refuses_a_bad_link_or_name_before_anything_is_written() {
    let env = Env::new("pair-bad");
    env.init();
    let before = fs::read_to_string(env.config_file()).unwrap();
    for args in [
        vec![
            "--json",
            "auth",
            "pair",
            "https://example.net/not-an-invite",
        ],
        vec![
            "--json",
            "auth",
            "pair",
            "http://127.0.0.1:9/pair/short#short",
        ],
        vec!["--json", "auth", "pair", "--name", "  ", FAKE_LINK],
        vec![
            "--json",
            "auth",
            "pair",
            "--name",
            &"n".repeat(101),
            FAKE_LINK,
        ],
    ] {
        let run = env.run(&args);
        run.assert_status(2);
        assert_eq!(run.error_code(), "invalid_argument", "{args:?}");
    }
    assert_eq!(fs::read_to_string(env.config_file()).unwrap(), before);
    assert!(!env.credentials_file().exists());
}

#[test]
fn auth_pair_needs_a_vault_and_one_not_already_connected() {
    let env = Env::new("pair-needs");
    let none = env.run(&["--json", "auth", "pair", FAKE_LINK]);
    assert_eq!(none.error_code(), "vault_not_configured");

    env.init();
    let config = format!(
        r#"{{"version":1,"vault":"{}","server":"http://127.0.0.1:9"}}"#,
        fs::canonicalize(env.vault()).unwrap().display()
    );
    fs::write(env.config_file(), config).unwrap();
    let connected = env.run(&["--json", "auth", "pair", FAKE_LINK]);
    assert_eq!(connected.error_code(), "invalid_argument");
    assert!(connected.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("auth logout"));
    assert!(!env.credentials_file().exists());
}

#[test]
fn an_unreachable_server_spends_nothing_and_writes_nothing() {
    let env = Env::new("pair-offline");
    env.init();
    let run = env.run(&["--json", "auth", "pair", FAKE_LINK]);
    assert_eq!(run.error_code(), "network_error");
    assert!(!env.credentials_file().exists());
    let saved = fs::read_to_string(env.config_file()).unwrap();
    assert!(!saved.contains("server"), "{saved}");
}

#[test]
fn a_read_only_pairing_refuses_every_write_before_touching_the_vault() {
    let env = Env::new("read-only");
    env.init();
    env.run(&["create", "kept", "--body", "original"])
        .assert_ok();
    env.fake_pairing("http://127.0.0.1:9", "read");
    let before = fs::read(env.note("kept")).unwrap();
    for args in [
        vec!["--json", "create", "new", "--body", "x"],
        vec!["--json", "append", "kept", "--body", "x"],
        vec!["--json", "edit", "kept"],
        vec!["--json", "rename", "kept", "renamed"],
        vec!["--json", "move", "kept", "--folder", "f"],
    ] {
        let run = env.run(&args);
        run.assert_status(1);
        assert_eq!(run.error_code(), "read_only", "{args:?}");
    }
    assert_eq!(env.ids(), ["kept"]);
    assert_eq!(fs::read(env.note("kept")).unwrap(), before);
    // Reading still works.
    assert_eq!(env.run(&["read", "kept"]).assert_ok().stdout, "original");

    // Another directory named with --vault is not the paired vault.
    let other = env.path("scratch");
    fs::create_dir_all(&other).unwrap();
    env.run(&[
        "--vault",
        other.to_str().unwrap(),
        "create",
        "n",
        "--body",
        "x",
    ])
    .assert_ok();
}

#[test]
fn a_write_pairing_writes_and_status_names_the_access() {
    let env = Env::new("write-pair");
    env.init();
    env.fake_pairing("http://127.0.0.1:9", "write");
    env.run(&["create", "n", "--body", "x"]).assert_ok();
    let status = env.run(&["--json", "status"]).json();
    assert_eq!(status["data"]["auth"], "paired");
    assert_eq!(status["data"]["access"], "write");
    assert!(env
        .run(&["status"])
        .assert_ok()
        .stdout
        .contains("paired (read and write)"));

    env.fake_pairing("http://127.0.0.1:9", "read");
    assert!(env
        .run(&["status"])
        .assert_ok()
        .stdout
        .contains("paired (read)"));
}

#[test]
fn logout_forgets_a_pairing_even_when_the_server_is_gone() {
    let env = Env::new("pair-logout");
    env.init();
    env.run(&["create", "kept", "--body", "x"]).assert_ok();
    env.fake_pairing("http://127.0.0.1:9", "write");
    env.run(&["--json", "auth", "logout"]).assert_ok();
    assert!(!env.credentials_file().exists());
    let saved = fs::read_to_string(env.config_file()).unwrap();
    assert!(
        !saved.contains("server") && !saved.contains("auth"),
        "{saved}"
    );
    assert_eq!(env.ids(), ["kept"]);
}

#[test]
fn a_paired_vault_with_no_credential_cannot_sync() {
    let env = Env::new("pair-missing");
    env.init();
    env.fake_pairing("http://127.0.0.1:9", "write");
    fs::remove_file(env.credentials_file()).unwrap();
    let run = env.run(&["--json", "sync"]);
    assert_eq!(run.error_code(), "auth_failed");
}

#[test]
fn init_on_another_path_forgets_a_pairing() {
    let env = Env::new("pair-reinit");
    env.init();
    env.fake_pairing("http://127.0.0.1:9", "write");
    let other = env.path("second vault");
    env.run(&["init", other.to_str().unwrap()]).assert_ok();
    assert!(!env.credentials_file().exists());
    let saved = fs::read_to_string(env.config_file()).unwrap();
    assert!(!saved.contains("auth"), "{saved}");
}
