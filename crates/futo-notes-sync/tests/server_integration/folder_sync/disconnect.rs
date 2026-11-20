//! Signing out of sync and back in.

use super::*;

/// A folder a peer deletes while this device is signed out of sync is
/// removed when it signs back in, never recorded again from here.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_folder_deleted_while_disconnected_is_removed_on_reconnect() {
    let server = server();
    let top = common::unique("folder-reconnect");
    let (gone, kept) = (format!("{top}/gone"), format!("{top}/kept"));
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top, &gone, &kept]).await;

    a.disconnect();
    b.store.delete_folder(&gone).expect("B deletes a folder");
    b.sync("B pushes the delete").await;
    a.reconnect().await;
    a.sync("A's first cycle after reconnecting").await;
    b.sync("B pulls whatever A pushed").await;

    finish(
        a,
        b,
        &top,
        &[&top, &kept],
        "after a delete while A was signed out",
    )
    .await;
}

/// The same, where this device wrote into the folder while signed out:
/// content wins, so the folder and the note survive on both devices.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_folder_written_into_while_disconnected_survives_a_peer_delete() {
    let server = server();
    let top = common::unique("folder-reconnect-content");
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top]).await;

    a.disconnect();
    a.store
        .create(&top, &format!("{top} offline"), "Written while signed out")
        .expect("A writes into the folder");
    b.store.delete_folder(&top).expect("B deletes the folder");
    b.sync("B pushes the delete").await;
    a.reconnect().await;
    a.sync("A's first cycle after reconnecting").await;
    b.sync("B pulls the note and the folder").await;
    a.sync("A settles").await;

    let note = format!("{top}/{top} offline.md");
    for device in [&a, &b] {
        assert_eq!(
            device.read(&note).as_deref(),
            Some("Written while signed out")
        );
    }
    finish(a, b, &top, &[&top], "after a delete while A wrote offline").await;
}
