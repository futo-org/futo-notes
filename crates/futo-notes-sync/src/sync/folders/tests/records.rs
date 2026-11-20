//! Applying pulled folder records.

use super::*;

fn apply(state: &mut ConnectedState, root: &TempRoot, id: &str, folder: &str) -> SyncSummary {
    let mut summary = SyncSummary::default();
    apply_record(
        state,
        root.path(),
        &object(id),
        &record_name(folder),
        &no_pre,
        &mut summary,
    )
    .unwrap();
    summary
}

#[test]
fn a_pulled_record_makes_its_folder_and_is_remembered() {
    let root = TempRoot::new();
    let mut state = state(FolderState::adopted_for_tests());

    let first = apply(&mut state, &root, "r1", "New/Deep");
    let repeat = apply(&mut state, &root, "r1", "New/Deep");

    assert!(root.path().join("New/Deep").is_dir());
    assert_eq!(first.local_writes_applied, 1);
    assert_eq!(repeat.local_writes_applied, 0, "a repeat is a no-op");
    assert!(state.folders.records["New/Deep"].contains_key("r1"));
}

#[test]
fn a_record_for_an_existing_folder_writes_nothing() {
    let root = TempRoot::new();
    root.dir("Here");
    let mut state = state(FolderState::adopted_for_tests());

    let summary = apply(&mut state, &root, "r1", "Here");

    assert_eq!(summary.local_writes_applied, 0);
    assert!(state.folders.records.contains_key("Here"));
    assert!(state.folders.spellings.is_empty());
}

/// A remembered record whose folder is missing reads as a local delete on the
/// next push, so a record whose folder cannot exist here is not remembered,
/// and the error reaches the caller, which holds the pull cursor for a retry.
#[test]
fn a_record_whose_folder_cannot_exist_here_is_not_remembered() {
    let root = TempRoot::new();
    root.file("Blocked", "a file where the folder belongs");
    let mut state = state(FolderState::adopted_for_tests());
    let mut summary = SyncSummary::default();

    let result = apply_record(
        &mut state,
        root.path(),
        &object("r1"),
        &record_name("Blocked"),
        &no_pre,
        &mut summary,
    );

    assert_eq!(result.unwrap_err().0, "Blocked");
    assert_eq!(
        std::fs::read_to_string(root.path().join("Blocked")).unwrap(),
        "a file where the folder belongs"
    );
    assert!(state.folders.records.is_empty());
}

#[test]
fn an_unusable_record_is_ignored() {
    let root = TempRoot::new();
    let mut state = state(FolderState::adopted_for_tests());
    let mut summary = SyncSummary::default();

    apply_record(
        &mut state,
        root.path(),
        &object("r1"),
        "../escape/.futo-folder",
        &no_pre,
        &mut summary,
    )
    .unwrap();

    assert!(!root.path().parent().unwrap().join("escape").exists());
    assert!(state.folders.records.is_empty());
    assert!(summary.failures.is_empty());
}

#[test]
fn the_on_disk_spelling_prefers_the_exact_name_then_an_equivalent_one() {
    let root = TempRoot::new();
    root.dir("Work/Plans");
    root.dir("caf\u{e9}");
    assert_eq!(
        on_disk_spelling(root.path(), "Work/Plans")
            .unwrap()
            .as_deref(),
        Some("Work/Plans")
    );
    assert_eq!(
        on_disk_spelling(root.path(), "work/plans")
            .unwrap()
            .as_deref(),
        Some("Work/Plans")
    );
    // NFD spelling of the NFC directory on disk.
    assert_eq!(
        on_disk_spelling(root.path(), "cafe\u{301}")
            .unwrap()
            .as_deref(),
        Some("caf\u{e9}")
    );
    assert_eq!(on_disk_spelling(root.path(), "Other").unwrap(), None);
}
