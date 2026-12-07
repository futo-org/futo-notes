//! The fallback secrets file holds a vault key and tokens in plaintext, so the
//! webview's file access must not reach it: `fs:allow-read-*` is granted over
//! every path under `$HOME` and `/tmp`, which includes the app data dir (and a
//! `FUTO_NOTES_DATA_DIR` anywhere in them). Tauri's scope matches a deny pattern
//! with the options used here and lets it win over every allow.

use std::path::Path;

const CAPABILITY: &str = include_str!("../../../capabilities/default.json");

/// The deny patterns of the `fs:scope` entries, as Tauri parses them.
fn denied() -> Vec<glob::Pattern> {
    let capability: serde_json::Value = serde_json::from_str(CAPABILITY).unwrap();
    capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|permission| permission["identifier"] == "fs:scope")
        .flat_map(|permission| permission["deny"].as_array().cloned().unwrap_or_default())
        .map(|entry| glob::Pattern::new(entry["path"].as_str().unwrap()).unwrap())
        .collect()
}

fn is_denied(path: &str) -> bool {
    let options = glob::MatchOptions {
        require_literal_separator: true,
        require_literal_leading_dot: false,
        ..Default::default()
    };
    denied()
        .iter()
        .any(|pattern| pattern.matches_path_with(Path::new(path), options))
}

#[test]
fn the_webview_cannot_read_the_fallback_secrets_file() {
    for path in [
        "/home/u/.local/share/com.futo.notes/.sync-secrets/secrets.json",
        "/home/u/.local/share/com.futo.notes/.sync-secrets/secrets.lock",
        "/home/u/.local/share/com.futo.notes/.sync-secrets",
        "/tmp/futo-worktree-data/.sync-secrets/secrets.json",
    ] {
        assert!(is_denied(path), "{path} is readable by the webview");
    }
}

#[test]
fn the_webview_can_still_reach_everything_else() {
    for path in [
        "/home/u/Documents/futo-notes/grocery list.md",
        "/home/u/.local/share/com.futo.notes/.app-config.json",
        "/tmp/futo-worktree-data/notes/a.md",
    ] {
        assert!(!is_denied(path), "{path} was denied");
    }
}
