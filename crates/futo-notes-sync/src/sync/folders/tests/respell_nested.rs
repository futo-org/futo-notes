//! A case-only folder rename reaching a case-insensitive device in pieces: a
//! subfolder's record may be respelled before its parent's, a note may be
//! pulled before either, and every name the checkpoint holds must follow the
//! directory, or the next push reads the mismatch as a rename back (or a
//! delete and a create) and undoes the peer's rename on every device.

use futo_notes_core::hash::hash_sha256;

use super::*;
use crate::checkpoint::ObjectState;

fn note_state(object_id: &str, body: &str) -> ObjectState {
    ObjectState {
        object_id: object_id.into(),
        version: 1,
        blob_key: format!("{object_id}-blob"),
        hash: Some(hash_sha256(body)),
        mtime_ms: None,
        size_bytes: Some(body.len() as u64),
    }
}

/// `Work` and `Work/Sub` on disk, each recorded twice: the peer's rename to
/// `work` and `work/sub` has been pulled (spelled `work`, filed under the
/// directory this disk holds) and its deletes of the old records are next.
fn renamed_pair() -> (TempRoot, ConnectedState) {
    let root = TempRoot::new();
    root.dir("Work/Sub");
    root.file("Work/a.md", "alpha");
    root.file("Work/Sub/b.md", "bravo");
    let mut folders = recorded(&[
        ("Work", "old"),
        ("Work", "new"),
        ("Work/Sub", "old-sub"),
        ("Work/Sub", "new-sub"),
    ]);
    folders.spellings.insert("new".into(), "work".into());
    folders
        .spellings
        .insert("new-sub".into(), "work/sub".into());
    let mut state = state(folders);
    state.object_map = HashMap::from([
        ("Work/a.md".to_owned(), note_state("a", "alpha")),
        ("Work/Sub/b.md".to_owned(), note_state("b", "bravo")),
    ]);
    (root, state)
}

/// The peer's push deletes the parent's old record, then the child's; a pull
/// can hold either, or both, and the deepest applies first.
#[test]
fn a_subfolder_respell_leaves_the_directory_above_it_alone() {
    let (root, mut state) = renamed_pair();
    let mut summary = SyncSummary::default();

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Work/Sub", "old-sub")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(exact_folder_exists(root.path(), "Work/sub").unwrap());
    assert!(
        !exact_folder_exists(root.path(), "work").unwrap(),
        "the parent keeps its spelling until its own record says otherwise"
    );
    assert_eq!(
        state.folders.records.keys().collect::<Vec<_>>(),
        ["Work", "Work/sub"],
        "each record is filed under a directory the disk lists, or the next \
         push re-records the folder it cannot find"
    );
}

#[test]
fn a_parent_respell_takes_its_subfolders_and_notes_along() {
    let (root, mut state) = renamed_pair();
    let mut summary = SyncSummary::default();

    // Only the child's removal arrived first; the parent's follows in a later pull.
    apply_removals(
        &mut state,
        root.path(),
        vec![removal("Work/Sub", "old-sub")],
        &no_pre,
        &mut summary,
    );
    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Work", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(exact_folder_exists(root.path(), "work/sub").unwrap());
    assert!(!exact_folder_exists(root.path(), "Work").unwrap());
    assert_eq!(
        state.folders.records.keys().collect::<Vec<_>>(),
        ["work", "work/sub"]
    );
    assert!(
        state.folders.spellings.is_empty(),
        "every record is filed under its own spelling now"
    );
    let mut notes: Vec<_> = state.object_map.keys().cloned().collect();
    notes.sort();
    assert_eq!(notes, ["work/a.md", "work/sub/b.md"]);
    assert_eq!(
        std::fs::read_to_string(root.path().join("work/sub/b.md")).unwrap(),
        "bravo"
    );
}

/// Both removals in one pull, in either order: the same end state.
#[test]
fn both_removals_in_one_pull_end_fully_respelled() {
    for order in [["Work", "Work/Sub"], ["Work/Sub", "Work"]] {
        let (root, mut state) = renamed_pair();
        let mut summary = SyncSummary::default();
        let removals = order
            .iter()
            .map(|folder| match *folder {
                "Work" => removal("Work", "old"),
                _ => removal("Work/Sub", "old-sub"),
            })
            .collect();

        let failed = apply_removals(&mut state, root.path(), removals, &no_pre, &mut summary);

        assert!(failed.is_empty(), "{order:?}");
        assert!(
            exact_folder_exists(root.path(), "work/sub").unwrap(),
            "{order:?}"
        );
        assert_eq!(
            state.folders.records.keys().collect::<Vec<_>>(),
            ["work", "work/sub"],
            "{order:?}"
        );
        assert!(state.folders.spellings.is_empty(), "{order:?}");
        assert!(state.object_map.contains_key("work/a.md"), "{order:?}");
    }
}

/// Two deletes aimed at one directory: the first respells it, and the second
/// must find the record where the respell re-filed it, not at the old name
/// (which a case-insensitive disk would still answer).
#[test]
fn a_second_removal_follows_the_directory_its_first_respelled() {
    let root = TempRoot::new();
    root.dir("Notes");
    let mut folders = recorded(&[("Notes", "mine"), ("Notes", "theirs")]);
    folders.spellings.insert("mine".into(), "notes".into());
    folders.spellings.insert("theirs".into(), "notes".into());
    let mut state = state(folders);
    let mut summary = SyncSummary::default();

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Notes", "mine"), removal("Notes", "theirs")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(
        !root.exists("Notes") && !root.exists("notes"),
        "both records are deleted, so the empty folder goes"
    );
    assert!(state.folders.records.is_empty());
}

/// A device that reconnects after the peer's rename knows the old record only
/// from the ancestry sign-out left, never in `records`: its delete still
/// settles the directory's spelling.
#[test]
fn an_ancestry_only_removal_still_respells_the_directory() {
    let root = TempRoot::new();
    root.dir("Notes");
    root.file("Notes/kept.md", "content");
    let mut folders = recorded(&[("Notes", "new")]);
    folders.spellings.insert("new".into(), "notes".into());
    let mut state = state(folders);
    state.object_map = HashMap::from([("Notes/kept.md".to_owned(), note_state("k", "content"))]);
    let mut summary = SyncSummary::default();

    let failed = apply_removals(
        &mut state,
        root.path(),
        vec![removal("Notes", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(failed.is_empty());
    assert!(exact_folder_exists(root.path(), "notes").unwrap());
    assert!(!exact_folder_exists(root.path(), "Notes").unwrap());
    assert_eq!(state.folders.records.keys().collect::<Vec<_>>(), ["notes"]);
    assert!(state.object_map.contains_key("notes/kept.md"));
}

/// An ancestry-only removal must never delete a folder its live record holds.
#[test]
fn an_ancestry_only_removal_never_removes_a_live_folder() {
    let root = TempRoot::new();
    root.dir("Notes");
    let mut state = state(recorded(&[("Notes", "new")]));
    let mut summary = SyncSummary::default();

    apply_removals(
        &mut state,
        root.path(),
        vec![removal("Notes", "old")],
        &no_pre,
        &mut summary,
    );

    assert!(root.exists("Notes"));
    assert_eq!(state.folders.records.keys().collect::<Vec<_>>(), ["Notes"]);
}

/// A pulled note is filed under the directory this disk holds only when the
/// disk cannot tell the two spellings apart. Linux can, so a note for `plans`
/// beside an existing `Plans` goes to its own folder.
#[test]
fn a_pulled_note_keeps_its_own_directory_where_the_disk_tells_spellings_apart() {
    let Some(root) = TempRoot::case_sensitive("a pulled note keeps its own directory") else {
        return;
    };
    root.dir("Plans");
    for name in ["plans/x.md", "Plans/x.md", "x.md", "nowhere/x.md"] {
        assert_eq!(
            filed_under_disk_directory(root.path(), name),
            name,
            "{name}"
        );
    }
    let probes: Vec<String> = std::fs::read_dir(root.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".sf-fold-"))
        .collect();
    assert!(probes.is_empty(), "left probes behind: {probes:?}");
}
