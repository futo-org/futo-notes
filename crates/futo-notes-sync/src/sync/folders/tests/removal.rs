//! Applying pulled record deletions: junk, content, ordering, spellings, retries.

use super::*;

#[test]
fn an_empty_folder_is_removed() {
    let root = TempRoot::new();
    root.dir("Gone");
    assert_eq!(
        remove_if_only_junk(root.path(), "Gone", &no_pre).unwrap(),
        RemoveOutcome::Removed
    );
    assert!(!root.exists("Gone"));
}

#[test]
fn a_folder_holding_only_junk_is_removed_with_its_junk() {
    let root = TempRoot::new();
    root.dir("Gone");
    for junk in [".DS_Store", "._x", "Thumbs.db", "desktop.ini"] {
        root.file(&format!("Gone/{junk}"), "junk");
    }
    assert_eq!(
        remove_if_only_junk(root.path(), "Gone", &no_pre).unwrap(),
        RemoveOutcome::Removed
    );
    assert!(!root.exists("Gone"));
}

#[test]
fn a_folder_holding_anything_but_junk_is_kept_untouched() {
    for (setup, kept) in [
        ("note", "Kept/note.md"),
        ("pdf", "Kept/report.pdf"),
        ("hidden file", "Kept/.hidden"),
        ("subfolder", "Kept/child"),
        ("hidden subfolder", "Kept/.obsidian"),
    ] {
        let root = TempRoot::new();
        root.dir("Kept");
        root.file("Kept/.DS_Store", "junk");
        match setup {
            "subfolder" | "hidden subfolder" => root.dir(kept),
            _ => root.file(kept, "user data"),
        }
        assert_eq!(
            remove_if_only_junk(root.path(), "Kept", &no_pre).unwrap(),
            RemoveOutcome::Kept,
            "{setup}"
        );
        assert!(root.exists(kept), "{setup}: content removed");
        assert!(
            root.exists("Kept/.DS_Store"),
            "{setup}: junk removed from a kept folder"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_named_like_junk_keeps_the_folder_and_its_target() {
    let root = TempRoot::new();
    let outside = TempRoot::new();
    outside.file("precious", "outside the vault");
    root.dir("Kept");
    std::os::unix::fs::symlink(
        outside.path().join("precious"),
        root.path().join("Kept/.DS_Store"),
    )
    .unwrap();

    assert_eq!(
        remove_if_only_junk(root.path(), "Kept", &no_pre).unwrap(),
        RemoveOutcome::Kept
    );
    assert!(outside.exists("precious"));
}

#[test]
fn a_missing_folder_or_a_file_at_its_path_is_never_touched() {
    let root = TempRoot::new();
    assert_eq!(
        remove_if_only_junk(root.path(), "Missing", &no_pre).unwrap(),
        RemoveOutcome::Absent
    );
    root.file("File", "a file where a folder was");
    assert_eq!(
        remove_if_only_junk(root.path(), "File", &no_pre).unwrap(),
        RemoveOutcome::Kept
    );
    assert!(root.exists("File"));
}

#[test]
fn removals_apply_deepest_first_whatever_order_they_arrive_in() {
    let root = TempRoot::new();
    root.dir("a/b/c");
    let mut state = state(recorded(&[("a", "ra"), ("a/b", "rb"), ("a/b/c", "rc")]));
    let mut summary = SyncSummary::default();

    apply_removals(
        &mut state,
        root.path(),
        vec![
            removal("a", "ra"),
            removal("a/b/c", "rc"),
            removal("a/b", "rb"),
        ],
        &no_pre,
        &mut summary,
    );

    assert!(!root.exists("a"));
    assert!(state.folders.records.is_empty());
    assert_eq!(summary.local_writes_applied, 3);
    assert!(summary.failures.is_empty());
}

#[test]
fn a_folder_another_live_record_names_stays() {
    let root = TempRoot::new();
    root.dir("Shared");
    let mut state = state(recorded(&[("Shared", "from-a"), ("Shared", "from-b")]));
    let mut summary = SyncSummary::default();

    apply_removals(
        &mut state,
        root.path(),
        vec![removal("Shared", "from-a")],
        &no_pre,
        &mut summary,
    );

    assert!(root.exists("Shared"));
    assert_eq!(
        state.folders.records["Shared"].keys().collect::<Vec<_>>(),
        ["from-b"]
    );
    assert_eq!(summary.local_writes_applied, 0);
}

#[test]
fn a_folder_this_device_is_recording_stays() {
    let root = TempRoot::new();
    root.dir("Mine");
    let mut folders = recorded(&[("Mine", "old")]);
    folders.pending.insert("Mine".into(), "mutation".into());
    let mut state = state(folders);
    let mut summary = SyncSummary::default();

    apply_removals(
        &mut state,
        root.path(),
        vec![removal("Mine", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(root.exists("Mine"));
}

/// A case-only rename `Notes` → `notes` on a case-sensitive disk: the peer
/// made `notes` beside `Notes`, so the old spelling is removed as usual.
#[test]
fn a_case_only_rename_removes_the_old_spelling_beside_the_new_one() {
    let Some(root) = TempRoot::case_sensitive("case-only rename beside the new spelling") else {
        return;
    };
    root.dir("Notes");
    root.dir("notes");
    let mut state = state(recorded(&[("Notes", "old"), ("notes", "new")]));
    let mut summary = SyncSummary::default();

    apply_removals(
        &mut state,
        root.path(),
        vec![removal("Notes", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(!exact_folder_exists(root.path(), "Notes").unwrap());
    assert!(exact_folder_exists(root.path(), "notes").unwrap());
}

/// The same rename arriving on a case-insensitive disk: the new record was
/// filed under the directory's old spelling. When the old record leaves, the
/// directory takes the new spelling and keeps its content.
#[test]
fn a_case_only_rename_respells_a_lone_directory() {
    let root = TempRoot::new();
    root.dir("Notes");
    root.file("Notes/kept.md", "content");
    let mut folders = recorded(&[("Notes", "old"), ("Notes", "new")]);
    folders.spellings.insert("new".into(), "notes".into());
    let mut state = state(folders);
    let mut summary = SyncSummary::default();

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Notes", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(!exact_folder_exists(root.path(), "Notes").unwrap());
    assert_eq!(
        std::fs::read_to_string(root.path().join("notes/kept.md")).unwrap(),
        "content"
    );
    assert_eq!(
        state.folders.records.keys().collect::<Vec<_>>(),
        ["notes"],
        "the record is filed under its own spelling now"
    );
    assert!(state.folders.spellings.is_empty());
    assert_eq!(summary.local_writes_applied, 1);
}

/// Two devices that made `Work` and `work` before syncing, where one disk can
/// hold only one: both records are filed under that one directory, so neither
/// device ever reads the other's spelling as a deleted folder.
#[test]
fn two_spellings_of_one_folder_share_its_directory_without_a_delete() {
    let root = TempRoot::new();
    root.dir("work");
    let mut folders = recorded(&[("work", "mine")]);
    folders.spellings.insert("theirs".into(), "Work".into());
    folders
        .records
        .get_mut("work")
        .unwrap()
        .insert("theirs".into(), 1);
    let mut state = state(folders);
    let mut summary = SyncSummary::default();

    // The peer deletes its spelling: the folder stays, under this spelling.
    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("work", "theirs")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(exact_folder_exists(root.path(), "work").unwrap());
    assert_eq!(
        state.folders.records["work"].keys().collect::<Vec<_>>(),
        ["mine"]
    );
}

/// A removal that fails (here: a note lands in the folder after the junk
/// check, so the directory is no longer empty when it is removed) keeps its
/// record and reports its change, so the pull cursor holds and the next pull
/// retries — the folder is never left on disk without a record, which the
/// next push would record again and so undo the peer's delete everywhere.
/// The failure comes from the directory's contents, not its permissions, so
/// it fails the same for root (CI) and for a normal user.
#[test]
fn a_failed_removal_keeps_its_record_for_a_retry() {
    let root = TempRoot::new();
    root.dir("Locked/Gone");
    let mut state = state(recorded(&[("Locked", "parent"), ("Locked/Gone", "r1")]));
    let mut summary = SyncSummary::default();
    let arrival = root.path().join("Locked/Gone/arrived.md");
    let note_lands = move |relative: &str| {
        if relative == "Locked/Gone" {
            std::fs::write(&arrival, "saved mid-removal").unwrap();
        }
    };

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Locked/Gone", "r1")],
        &note_lands,
        &mut summary,
    );

    assert_eq!(failed, [7]);
    assert!(root.exists("Locked/Gone/arrived.md"));
    assert!(state.folders.records["Locked/Gone"].contains_key("r1"));
    assert_eq!(summary.failures.len(), 1);
}

/// A folder known only from the ancestry a disconnect left (no live record
/// here) is removed when its deleted record arrives on reconnect.
#[test]
fn a_removal_known_only_from_ancestry_still_removes_the_folder() {
    let root = TempRoot::new();
    root.dir("Deleted while away");
    let mut state = state(FolderState::adopted_for_tests());
    let mut summary = SyncSummary::default();

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Deleted while away", "r1")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(!root.exists("Deleted while away"));
}

#[test]
fn a_folder_counts_as_present_only_under_its_exact_spelling() {
    let root = TempRoot::new();
    root.dir("proj/Inner");
    root.file("file", "not a folder");
    assert!(exact_folder_exists(root.path(), "proj").unwrap());
    assert!(exact_folder_exists(root.path(), "proj/Inner").unwrap());
    // What a case-only rename `Proj` → `proj` leaves on a case-insensitive
    // filesystem: a lookup of `Proj` would still succeed there.
    assert!(!exact_folder_exists(root.path(), "Proj").unwrap());
    assert!(!exact_folder_exists(root.path(), "proj/inner").unwrap());
    assert!(!exact_folder_exists(root.path(), "file").unwrap());
    assert!(!exact_folder_exists(root.path(), "missing/deeper").unwrap());
}
