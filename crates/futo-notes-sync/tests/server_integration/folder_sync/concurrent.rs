//! Content wins over a concurrent folder delete.

use super::*;

/// 2A: a note added on B while A deletes the folder offline is never lost,
/// and the folder holding it survives on both devices.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_note_added_during_a_concurrent_folder_delete_survives() {
    let server = server();
    let top = common::unique("folder-delete-race");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store
        .delete_folder(&top)
        .expect("A deletes the folder offline");
    b.store
        .create(
            &top,
            &format!("{top} added"),
            "Written on B while A was offline",
        )
        .expect("B adds a note to the folder");
    b.sync("B pushes its new note").await;
    a.sync("A pushes the delete, pulls B's note").await;
    b.sync("B pulls A's delete").await;
    a.sync("A settles").await;

    let added = format!("{top}/{top} added.md");
    for device in [&a, &b] {
        assert_eq!(
            device.read(&added).as_deref(),
            Some("Written on B while A was offline"),
        );
    }
    finish(a, b, &top, &[&top], "after a concurrent delete and add").await;
}

/// 2A for folders: an empty subfolder made during a concurrent delete of its
/// parent survives, with its parent, on both devices.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_subfolder_added_during_a_concurrent_folder_delete_survives() {
    let server = server();
    let top = common::unique("folder-delete-race-subfolder");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    let child = format!("{top}/made on B");
    a.store
        .delete_folder(&top)
        .expect("A deletes the folder offline");
    b.store.create_folder(&child).expect("B adds a subfolder");
    b.sync("B pushes its subfolder").await;
    a.sync("A pushes the delete, pulls B's subfolder").await;
    b.sync("B pulls A's delete").await;
    a.sync("A pulls the re-recorded parent").await;

    finish(
        a,
        b,
        &top,
        &[&top, &child],
        "after a concurrent delete and subfolder",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_note_edited_during_a_concurrent_folder_delete_keeps_the_edit() {
    let server = server();
    let top = common::unique("folder-delete-race-edit");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store
        .delete_folder(&top)
        .expect("A deletes the folder offline");
    b.store
        .write(&format!("{top}/{top} note"), "Edited on B", None)
        .expect("B edits the folder's note");
    b.sync("B pushes its edit").await;
    a.sync("A pushes the delete, pulls B's edit").await;
    b.sync("B pulls A's delete").await;
    a.sync("A settles").await;

    let bodies: Vec<String> = [&a, &b]
        .iter()
        .flat_map(|device| device.paths_of(&top))
        .filter(|path| path.ends_with(".md"))
        .collect();
    for device in [&a, &b] {
        let edited = device
            .paths_of(&top)
            .into_iter()
            .filter(|path| path.ends_with(".md"))
            .filter_map(|path| device.read(&path))
            .any(|body| body == "Edited on B");
        assert!(edited, "the edit was lost; notes now at {bodies:?}");
    }
    assert_same_folders(&a, &b, &top, "after a concurrent delete and edit");
    let expected = a.folders_under(&top);
    let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
    finish(a, b, &top, &expected, "after a concurrent delete and edit").await;
}
