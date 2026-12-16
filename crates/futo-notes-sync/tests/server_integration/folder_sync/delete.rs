//! Deleting folders and their last notes.

use super::*;

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_a_folder_of_notes_removes_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-delete-notes");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;

    assert_eq!(
        b.read(&format!("{top} note.md")).as_deref(),
        Some("Inside the folder"),
        "the folder's note moves up on B too"
    );
    finish(a, b, &top, &[], "after a folder-of-notes delete").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_an_empty_folder_removes_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-delete-empty");
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top]).await;

    a.store
        .delete_folder(&top)
        .expect("A deletes the empty folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;

    finish(a, b, &top, &[], "after deleting an empty folder").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_a_folder_removes_its_nested_folders_on_the_peer() {
    let server = server();
    let top = common::unique("folder-delete-nested");
    let deep = format!("{top}/a/b/c");
    let mut a = Device::connect(&server).await;
    a.store
        .create_folder(&deep)
        .expect("A creates a nested folder");
    a.store
        .create(
            &format!("{top}/a"),
            &format!("{top} note"),
            "Mid-level note",
        )
        .expect("A writes a note half way down");
    a.sync("A baseline").await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;
    assert_eq!(b.folders_under(&top).len(), 4, "baseline: B holds the tree");

    // The desktop delete: notes move up, the rest of the tree is trashed.
    a.store
        .delete_folder_with(&top, |folder| {
            std::fs::remove_dir_all(folder).map_err(|error| error.to_string())
        })
        .expect("A deletes the tree");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;

    // Moving up keeps `a`: `top/a/note` lands at `a/note`, outside this test's
    // prefix, so nothing named after `top` is left.
    finish(a, b, &top, &[], "after deleting a nested tree").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_a_folder_holding_an_image_removes_it_on_the_peer() {
    let server = server();
    let top = common::unique("folder-delete-image");
    let mut a = Device::connect(&server).await;
    a.store
        .create(&top, &format!("{top} note"), "Has a picture")
        .expect("A creates a note");
    std::fs::write(
        a.vault.join(&top).join(format!("{top}.png")),
        b"\x89PNG\r\n\x1a\nfake",
    )
    .expect("A adds an image");
    a.sync("A baseline").await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;
    assert!(
        b.vault.join(&top).join(format!("{top}.png")).is_file(),
        "baseline: the image must reach B"
    );

    // Tauri's `local_notes_delete_folder` hands the remaining tree to the
    // system trash; removing it is the same change as far as sync can see.
    a.store
        .delete_folder_with(&top, |folder| {
            std::fs::remove_dir_all(folder).map_err(|error| error.to_string())
        })
        .expect("A deletes the folder the desktop way");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;

    finish(a, b, &top, &[], "after deleting a folder holding an image").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_the_last_note_keeps_the_folder_on_both_devices() {
    let server = server();
    let top = common::unique("folder-last-note-deleted");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store
        .delete(&format!("{top}/{top} note"))
        .expect("A deletes the folder's only note");
    a.sync("A pushes").await;
    b.sync("B pulls").await;

    finish(a, b, &top, &[&top], "after deleting a folder's last note").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn moving_the_last_note_out_keeps_the_folder_on_both_devices() {
    let server = server();
    let top = common::unique("folder-move-last-out");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store
        .move_note(&format!("{top}/{top} note"), "")
        .expect("A moves the folder's only note to the root");
    a.sync("A pushes the move").await;
    b.sync("B pulls the move").await;

    finish(a, b, &top, &[&top], "after moving the last note out").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn both_devices_deleting_the_same_folder_converges() {
    let server = server();
    let top = common::unique("folder-delete-both");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store.delete_folder(&top).expect("A deletes the folder");
    b.store
        .delete_folder(&top)
        .expect("B deletes it too, offline");
    a.sync("A pushes").await;
    b.sync("B pushes and pulls").await;
    a.sync("A pulls").await;

    let note = format!("{top} note.md");
    for device in [&a, &b] {
        assert_eq!(device.read(&note).as_deref(), Some("Inside the folder"));
    }
    finish(a, b, &top, &[], "after both deleted one folder").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn deleting_and_recreating_a_folder_before_syncing_keeps_it() {
    let server = server();
    let top = common::unique("folder-delete-recreate");
    let (mut a, mut b) = pair_sharing_empty_folders(&server, &top, &[&top]).await;

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.store.create_folder(&top).expect("A makes it again");
    a.sync("A pushes").await;
    b.sync("B pulls").await;

    finish(a, b, &top, &[&top], "after a delete and re-create").await;
}
