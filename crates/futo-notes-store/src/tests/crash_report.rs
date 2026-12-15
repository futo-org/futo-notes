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

    let scrubbed: serde_json::Value = serde_json::from_str(
        &store
            .scrub_crash_report("crash-1.json", &report.to_string())
            .unwrap(),
    )
    .unwrap();

    assert_eq!(
        scrubbed["error"],
        "cannot read <vault>/<folder>/<note>.md while saving <note>"
    );
    assert_eq!(scrubbed["route"], "/note/<note>");
    assert_eq!(store.scrub_crash_report("crash-1.json", "[]"), None);
    assert_eq!(store.scrub_crash_report("export.json", "{}"), None);
}

#[test]
fn a_vault_that_cannot_be_listed_still_has_its_paths_scrubbed() {
    let root = TestRoot::new();
    let missing = root.0.join("gone");
    let store = LocalNoteStore::new(missing.clone());
    let report = serde_json::json!({
        "error": format!("cannot read {}/Secret/plan b.md", missing.to_string_lossy()),
    });

    let scrubbed: serde_json::Value = serde_json::from_str(
        &store
            .scrub_crash_report("crash-1.json", &report.to_string())
            .unwrap(),
    )
    .unwrap();

    assert_eq!(scrubbed["error"], "cannot read <vault>/<folder>/<note>.md");
}

#[test]
fn strict_crash_scrubbing_defers_when_the_source_vault_vanishes() {
    let root = TestRoot::new();
    let vault = root.0.join("vault");
    std::fs::create_dir(&vault).unwrap();
    let store = LocalNoteStore::adopted(vault.clone());
    store.create("", "private diary", "").unwrap();
    let report = r#"{"error":"failed to read private diary"}"#;

    let scrubbed = store
        .scrub_crash_report_with_vault_listing("crash-1.json", report)
        .unwrap();
    assert_eq!(scrubbed, r#"{"error":"failed to read <note>"}"#);

    std::fs::rename(&vault, root.0.join("detached")).unwrap();
    assert_eq!(
        store.scrub_crash_report_with_vault_listing("crash-1.json", report),
        None
    );
}

#[cfg(unix)]
#[test]
fn a_vault_under_a_symlinked_folder_is_scrubbed_in_both_spellings() {
    let root = TestRoot::new();
    // A symlinked Documents folder. The temp dir may itself sit behind a
    // symlink (macOS /var), so resolve it first: the two spellings are then
    // exactly the link and its target.
    let documents = std::fs::canonicalize(&root.0).unwrap().join("documents");
    let real_vault = documents.join("vault");
    std::fs::create_dir_all(&real_vault).unwrap();
    let linked_documents = documents.with_file_name("linked documents");
    std::os::unix::fs::symlink(&documents, &linked_documents).unwrap();
    let store = LocalNoteStore::new(linked_documents.join("vault"));
    store.create("Work", "plan b", "").unwrap();
    let report = serde_json::json!({
        "error": format!(
            "cannot read {}/vault/Work/plan b.md or {}/Work/plan b.md",
            linked_documents.to_string_lossy(),
            real_vault.to_string_lossy(),
        ),
    });

    let scrubbed: serde_json::Value = serde_json::from_str(
        &store
            .scrub_crash_report("crash-1.json", &report.to_string())
            .unwrap(),
    )
    .unwrap();

    assert_eq!(
        scrubbed["error"],
        "cannot read <vault>/<folder>/<note>.md or <vault>/<folder>/<note>.md"
    );
}
