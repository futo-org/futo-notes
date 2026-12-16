//! A process that dies between the two renames of a pulled case-only folder
//! respell must not cost the folder's notes anywhere: the next sync restores
//! the folder before its scan can read it as deleted.

use futo_notes_core::hash::hash_sha256;

use super::*;
use crate::checkpoint::{self, ObjectState};
use crate::fault_injection::{FaultServer, Route};
use crate::journal::SyncRunJournal;
use crate::sync::cycle;

fn hop_leftovers(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".sf-fhop-"))
        .collect()
}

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

/// `Proj` holds two synced notes; a peer's case-only rename to `proj` arrives
/// as the removal of the old record next to a new one spelled `proj`.
fn synced_proj(root: &Path, base_url: &str) -> ConnectedState {
    std::fs::create_dir_all(root.join("Proj")).unwrap();
    std::fs::write(root.join("Proj/a.md"), "alpha").unwrap();
    std::fs::write(root.join("Proj/b.md"), "bravo").unwrap();
    let mut folders = recorded(&[("Proj", "old"), ("Proj", "new")]);
    folders.spellings.insert("new".into(), "proj".into());
    let mut state = state(folders);
    state.base_url = base_url.into();
    state.object_map = HashMap::from([
        ("Proj/a.md".to_owned(), note_state("a", "alpha")),
        ("Proj/b.md".to_owned(), note_state("b", "bravo")),
    ]);
    state.max_version = 1;
    state.pull_cursor = 1;
    checkpoint::save(root, &mut state).unwrap();
    state
}

fn crash_in_respell(root: &Path, state: &ConnectedState) {
    let mut crashed = state.clone();
    super::super::disk::CRASH_AFTER_HOP.with(|crash| crash.set(true));
    let failed = apply_removals(
        &mut crashed,
        root,
        vec![removal("Proj", "old")],
        &no_pre,
        &mut SyncSummary::default(),
    );
    assert_eq!(failed, [7], "the respell stopped");
    assert!(!exact_folder_exists(root, "Proj").unwrap());
    assert!(!exact_folder_exists(root, "proj").unwrap());
    assert!(!hop_leftovers(root).is_empty(), "the folder is in its hop");
}

#[tokio::test]
async fn a_crash_between_the_renames_deletes_no_note_on_the_next_sync() {
    let root = TempRoot::new();
    let server = FaultServer::new().start();
    let state = synced_proj(root.path(), &server.base_url);
    crash_in_respell(root.path(), &state);

    // A restart: the checkpoint on disk is the one from before the respell.
    let restarted = crate::fault_injection::restart_from_checkpoint(root.path(), &state);
    let (summary, after) = cycle(
        &restarted,
        root.path(),
        &|_| {},
        &no_pre,
        &SyncRunJournal::disabled(),
    )
    .await
    .unwrap();

    assert!(summary.failures.is_empty(), "{summary:?}");
    assert_eq!(
        server.requests(Route::DeleteObject),
        0,
        "nothing tombstoned"
    );
    assert_eq!(server.requests(Route::CreateObject), 0);
    assert_eq!(server.requests(Route::UpdateObject), 0);
    // One spelling holds both notes, and it is the one the checkpoint records.
    assert_eq!(
        std::fs::read_to_string(root.path().join("Proj/a.md")).unwrap(),
        "alpha"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("Proj/b.md")).unwrap(),
        "bravo"
    );
    assert!(hop_leftovers(root.path()).is_empty());
    assert!(after.object_map.contains_key("Proj/a.md"));
    assert!(after.object_map.contains_key("Proj/b.md"));
    assert!(after.folders.records.contains_key("Proj"));
    assert!(exact_folder_exists(root.path(), "Proj").unwrap());
}

#[test]
fn a_restored_folder_takes_the_rename_again_on_the_next_pull() {
    let root = TempRoot::new();
    let state = synced_proj(root.path(), "http://127.0.0.1:1");
    crash_in_respell(root.path(), &state);

    recover_interrupted_respells(root.path(), &no_pre).unwrap();
    let mut retried = state.clone();
    let failed = apply_removals(
        &mut retried,
        root.path(),
        vec![removal("Proj", "old")],
        &no_pre,
        &mut SyncSummary::default(),
    );

    assert!(failed.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.path().join("proj/a.md")).unwrap(),
        "alpha"
    );
    assert!(hop_leftovers(root.path()).is_empty());
    assert_eq!(retried.folders.records.keys().collect::<Vec<_>>(), ["proj"]);
}

/// The crash came before the first rename: the intent is all that is left.
#[test]
fn an_intent_without_a_hop_is_discarded() {
    let root = TempRoot::new();
    root.dir("Proj");
    root.file("Proj/a.md", "alpha");
    let (_, sidecar) = hop_names("Proj", "proj");
    root.file(&sidecar, r#"["Proj","proj"]"#);

    recover_interrupted_respells(root.path(), &no_pre).unwrap();

    assert!(hop_leftovers(root.path()).is_empty());
    assert!(exact_folder_exists(root.path(), "Proj").unwrap());
}

/// A name taken since the crash is never overwritten: the folder takes the
/// other spelling, and when both are taken, a visible name of its own.
#[test]
fn a_taken_spelling_never_swallows_the_stranded_folder() {
    let Some(root) = TempRoot::case_sensitive("a taken spelling never swallows the folder") else {
        return;
    };
    let (hop, sidecar) = hop_names("Proj", "proj");
    root.dir(&hop);
    root.file(&format!("{hop}/a.md"), "alpha");
    root.file(&sidecar, r#"["Proj","proj"]"#);
    root.dir("Proj");
    root.file("Proj/new.md", "someone else's");

    recover_interrupted_respells(root.path(), &no_pre).unwrap();

    assert_eq!(
        std::fs::read_to_string(root.path().join("proj/a.md")).unwrap(),
        "alpha"
    );
    assert!(exact_folder_exists(root.path(), "Proj").unwrap());
    assert!(hop_leftovers(root.path()).is_empty());

    let (hop, sidecar) = hop_names("Proj", "proj");
    root.dir(&hop);
    root.file(&format!("{hop}/b.md"), "bravo");
    root.file(&sidecar, r#"["Proj","proj"]"#);

    recover_interrupted_respells(root.path(), &no_pre).unwrap();

    assert_eq!(
        std::fs::read_to_string(root.path().join("Proj (interrupted rename)/b.md")).unwrap(),
        "bravo"
    );
    assert!(hop_leftovers(root.path()).is_empty());
}

/// Every name the folder could go back to is taken, so the restore fails and
/// the folder stays hidden in its hop. The cycle must stop with an error, not
/// scan without the folder's notes and tombstone them; once a name is free the
/// next cycle recovers the folder.
#[tokio::test]
async fn a_failed_restore_stops_the_push_before_any_delete_and_the_next_cycle_recovers() {
    let root = TempRoot::new();
    let server = FaultServer::new().start();
    let mut state = synced_proj(root.path(), &server.base_url);
    let (hop, sidecar) = hop_names("Proj", "Other");
    std::fs::rename(root.path().join("Proj"), root.path().join(&hop)).unwrap();
    root.file(&sidecar, r#"["Proj","Other"]"#);
    root.dir("Proj");
    root.dir("Other");
    root.dir("Proj (interrupted rename)");
    // The occupied names are part of the map's folder; the checkpoint stays valid.
    checkpoint::save(root.path(), &mut state).unwrap();

    assert!(recover_interrupted_respells(root.path(), &no_pre).is_err());
    let failed = cycle(
        &state,
        root.path(),
        &|_| {},
        &no_pre,
        &SyncRunJournal::disabled(),
    )
    .await;

    assert!(failed.is_err(), "the cycle refused to scan");
    assert_eq!(
        server.requests(Route::DeleteObject),
        0,
        "nothing tombstoned"
    );
    assert!(
        root.exists(&format!("{hop}/a.md")),
        "the notes are untouched"
    );

    std::fs::remove_dir(root.path().join("Proj")).unwrap();
    let (summary, after) = cycle(
        &state,
        root.path(),
        &|_| {},
        &no_pre,
        &SyncRunJournal::disabled(),
    )
    .await
    .unwrap();

    assert!(summary.failures.is_empty(), "{summary:?}");
    assert_eq!(server.requests(Route::DeleteObject), 0);
    assert_eq!(
        std::fs::read_to_string(root.path().join("Proj/a.md")).unwrap(),
        "alpha"
    );
    assert!(hop_leftovers(root.path()).is_empty());
    assert!(after.object_map.contains_key("Proj/a.md"));
}
