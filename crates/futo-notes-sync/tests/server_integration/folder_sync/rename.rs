//! Renaming and moving folders, case-only renames included.

use super::*;

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn renaming_an_empty_folder_renames_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-rename-empty");
    let old = format!("{top}/old");
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top, &old]).await;

    let new = format!("{top}/new");
    a.store
        .rename_folder(&old, &new)
        .expect("A renames the folder");
    a.sync("A pushes the rename").await;
    b.sync("B pulls the rename").await;

    finish(a, b, &top, &[&top, &new], "after renaming an empty folder").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn renaming_a_folder_of_notes_renames_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-rename-notes");
    let old = format!("{top}/old");
    let mut a = Device::connect(&server).await;
    a.store
        .create(&old, &format!("{top} one"), "One")
        .expect("A writes one");
    a.store
        .create_folder(&format!("{old}/empty child"))
        .expect("A makes an empty subfolder");
    a.store
        .create(&format!("{old}/deep"), &format!("{top} two"), "Two")
        .expect("A writes two");
    a.sync("A baseline").await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;

    let new = format!("{top}/new");
    a.store
        .rename_folder(&old, &new)
        .expect("A renames the folder");
    a.sync("A pushes the rename").await;
    b.sync("B pulls the rename").await;

    for device in [&a, &b] {
        assert_eq!(
            device.read(&format!("{new}/{top} one.md")).as_deref(),
            Some("One")
        );
        assert_eq!(
            device.read(&format!("{new}/deep/{top} two.md")).as_deref(),
            Some("Two")
        );
    }
    let (deep, child) = (format!("{new}/deep"), format!("{new}/empty child"));
    finish(
        a,
        b,
        &top,
        &[&top, &new, &deep, &child],
        "after renaming a folder of notes",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn moving_a_folder_into_another_moves_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-move");
    let (moved, target) = (format!("{top}/moved"), format!("{top}/target"));
    let mut a = Device::connect(&server).await;
    a.store.create_folder(&target).expect("A makes the target");
    a.store
        .create(&moved, &format!("{top} note"), "Moving")
        .expect("A writes into the folder to move");
    a.sync("A baseline").await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;

    a.store
        .move_folder(&moved, &target)
        .expect("A moves the folder");
    a.sync("A pushes the move").await;
    b.sync("B pulls the move").await;

    let landed = format!("{target}/moved");
    assert_eq!(
        b.read(&format!("{landed}/{top} note.md")).as_deref(),
        Some("Moving")
    );
    finish(
        a,
        b,
        &top,
        &[&top, &target, &landed],
        "after moving a folder",
    )
    .await;
}
