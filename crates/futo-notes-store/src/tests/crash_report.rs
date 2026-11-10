use super::*;

#[test]
fn a_crash_report_loses_this_vaults_paths_and_note_names() {
    let root = TestRoot::new();
    let store = store(&root);
    store.create("Work", "grocery list", "").unwrap();
    let vault = root.0.to_string_lossy();
    let report = serde_json::json!({
        "error": format!("cannot read {vault}/Work/grocery list.md while saving grocery list"),
        "route": "/note/Work%2Fgrocery%20list",
    });

    let scrubbed: serde_json::Value =
        serde_json::from_str(&store.scrub_crash_report(&report.to_string()).unwrap()).unwrap();

    assert_eq!(
        scrubbed["error"],
        "cannot read <vault>/<folder>/<note>.md while saving <note>"
    );
    assert_eq!(scrubbed["route"], "/note/<note>");
    assert_eq!(store.scrub_crash_report("[]"), None);
}

#[test]
fn a_vault_that_cannot_be_listed_still_has_its_paths_scrubbed() {
    let root = TestRoot::new();
    let missing = root.0.join("gone");
    let store = LocalNoteStore::new(missing.clone());
    let report = serde_json::json!({
        "error": format!("cannot read {}/Secret/plan b.md", missing.to_string_lossy()),
    });

    let scrubbed: serde_json::Value =
        serde_json::from_str(&store.scrub_crash_report(&report.to_string()).unwrap()).unwrap();

    assert_eq!(scrubbed["error"], "cannot read <vault>/<folder>/<note>.md");
}
