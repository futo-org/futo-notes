//! Updating from a version without folder records.

use super::*;

/// A device updating from a version without folder records reads the
/// server's records before it records anything: it gains the recorded
/// folders it lacks and never reads one as deleted.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn an_updated_device_adopts_recorded_folders_and_deletes_none() {
    let server = server();
    let top = common::unique("folder-upgrade-adopt");
    let (lost, kept) = (format!("{top}/pruned while old"), format!("{top}/kept"));
    let (a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top, &lost, &kept]).await;

    // While B ran the old version its projection pruned a folder that the
    // old version thought was empty.
    std::fs::remove_dir(b.vault.join(&lost)).expect("old B prunes a folder");
    b.relaunch_as_upgraded_from_before_folder_records().await;
    b.sync("B's first cycle on the new version").await;
    b.sync("B's second cycle").await;

    finish(a, b, &top, &[&top, &kept, &lost], "after B updated").await;
}

/// A folder only the updating device has (an empty folder made on the old
/// version) reaches the other device once the update is in.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn an_updated_device_records_folders_only_it_had() {
    let server = server();
    let top = common::unique("folder-upgrade-record");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;
    let local_only = format!("{top}/made while old");
    std::fs::create_dir(b.vault.join(&local_only)).expect("old B makes an empty folder");

    b.relaunch_as_upgraded_from_before_folder_records().await;
    b.sync("B's first cycle on the new version").await;
    b.sync("B's second cycle").await;
    a.sync("A pulls").await;

    finish(a, b, &top, &[&top, &local_only], "after B updated").await;
}

/// Updating does not record a folder a second time: after B updates, one
/// delete on A still removes the folder from both.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_delete_after_an_update_still_reaches_both_devices() {
    let server = server();
    let top = common::unique("folder-upgrade-delete");
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top]).await;

    b.relaunch_as_upgraded_from_before_folder_records().await;
    b.sync("B's first cycle on the new version").await;
    b.sync("B's second cycle").await;
    a.sync("A pulls whatever B recorded").await;

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;
    a.sync("A settles").await;

    finish(a, b, &top, &[], "after a delete following B's update").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_case_only_folder_rename_renames_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-rename-case");
    let (old, new) = (format!("{top}/Plans"), format!("{top}/plans"));
    let mut a = Device::connect(&server).await;
    a.store
        .create_folder(&format!("{old}/Empty"))
        .expect("A makes an empty subfolder");
    a.store
        .create(&old, &format!("{top} note"), "Planned")
        .expect("A writes a note");
    a.sync("A baseline").await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;

    a.store
        .rename_folder(&old, &new)
        .expect("A changes only the case");
    a.sync("A pushes the rename").await;
    b.sync("B pulls the rename").await;

    assert_eq!(
        b.read(&format!("{new}/{top} note.md")).as_deref(),
        Some("Planned")
    );
    let empty = format!("{new}/Empty");
    finish(
        a,
        b,
        &top,
        &[&top, &new, &empty],
        "after a case-only rename",
    )
    .await;
}
