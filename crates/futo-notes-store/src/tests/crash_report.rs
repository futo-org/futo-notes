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

    let scrubbed: serde_json::Value =
        serde_json::from_str(&store.scrub_crash_report(&report.to_string()).unwrap()).unwrap();

    assert_eq!(
        scrubbed["error"],
        "cannot read <vault>/<folder>/<note>.md or <vault>/<folder>/<note>.md"
    );
}

#[test]
fn a_pending_crash_report_is_scrubbed_before_a_vault_migration_copies_it() {
    let source = TestRoot::new();
    let destination = TestRoot::new();
    let old_store = store(&source);
    old_store.create("Clients", "Payroll plan", "").unwrap();
    let old_vault = source.0.to_string_lossy().into_owned();
    let report = serde_json::json!({
        "error": format!("cannot read {old_vault}/Clients/Payroll plan.md while saving Payroll plan"),
        "stack": format!("at {old_vault}/Clients/Payroll plan.md"),
        "user_description": "what I typed",
    });
    let crashlogs = source.0.join(".crashlogs");
    fs::create_dir_all(&crashlogs).unwrap();
    fs::write(crashlogs.join("crash-1.json"), report.to_string()).unwrap();
    fs::write(crashlogs.join("crash-2.json"), "not json").unwrap();

    old_store.stage_vault_migration(&destination.0).unwrap();

    // The migrated vault's store only knows its own root.
    let new_store = store(&destination);
    let copied = fs::read_to_string(destination.0.join(".crashlogs/crash-1.json")).unwrap();
    let shown = new_store.scrub_crash_report(&copied).unwrap();
    for text in [&copied, &shown] {
        assert!(!text.contains(&old_vault), "{text}");
        assert!(!text.contains("Payroll"), "{text}");
        assert!(!text.contains("Clients"), "{text}");
    }
    assert!(shown.contains("what I typed"));
    assert_eq!(
        fs::read_to_string(destination.0.join(".crashlogs/crash-2.json")).unwrap(),
        "not json"
    );
    // The original vault stays a complete copy source until finalize.
    assert_eq!(
        old_store
            .finalize_vault_migration(&destination.0, true)
            .unwrap(),
        VaultMigrationFinalization::Finalized
    );
}
