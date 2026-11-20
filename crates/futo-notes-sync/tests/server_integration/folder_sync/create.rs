//! Creating folders, alone and on both devices at once.

use super::*;

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn an_empty_folder_created_on_one_device_appears_on_the_peer() {
    let server = server();
    let top = common::unique("folder-create-empty");
    let mut a = Device::connect(&server).await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;

    a.store
        .create_folder(&top)
        .expect("A creates an empty folder");
    a.sync("A pushes the folder").await;
    b.sync("B pulls the folder").await;

    finish(a, b, &top, &[&top], "after creating an empty folder").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn nested_empty_folders_created_on_one_device_appear_on_the_peer() {
    let server = server();
    let top = common::unique("folder-create-nested");
    let deep = format!("{top}/a/b/c");
    let mut a = Device::connect(&server).await;
    let mut b = Device::connect(&server).await;
    b.sync("B baseline").await;

    a.store
        .create_folder(&deep)
        .expect("A creates a nested folder");
    a.sync("A pushes").await;
    b.sync("B pulls").await;

    let (one, two) = (format!("{top}/a"), format!("{top}/a/b"));
    finish(
        a,
        b,
        &top,
        &[&top, &one, &two, &deep],
        "after a nested create",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn both_devices_creating_the_same_folder_leaves_one_folder() {
    let server = server();
    let top = common::unique("folder-create-both");
    let mut a = Device::connect(&server).await;
    let mut b = Device::connect(&server).await;
    a.sync("A baseline").await;
    b.sync("B baseline").await;

    a.store.create_folder(&top).expect("A creates the folder");
    b.store
        .create_folder(&top)
        .expect("B creates the same folder");
    a.sync("A pushes").await;
    b.sync("B pushes and pulls A's").await;
    a.sync("A pulls B's").await;
    assert_same_folders(&a, &b, &top, "after both created one folder");

    // Each device recorded the folder; a delete on either one must remove
    // every record, or the other device's record would bring it back.
    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;
    a.sync("A settles").await;

    finish(a, b, &top, &[], "after both created, then one deleted").await;
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn both_devices_creating_the_same_folder_with_different_notes_merges_them() {
    let server = server();
    let top = common::unique("folder-create-both-notes");
    let mut a = Device::connect(&server).await;
    let mut b = Device::connect(&server).await;
    a.sync("A baseline").await;
    b.sync("B baseline").await;

    a.store
        .create(&top, &format!("{top} from A"), "A's note")
        .expect("A writes into a new folder");
    b.store
        .create(&top, &format!("{top} from B"), "B's note")
        .expect("B writes into the same new folder");
    a.sync("A pushes").await;
    b.sync("B pushes and pulls").await;
    a.sync("A pulls").await;

    for device in [&a, &b] {
        assert_eq!(
            device.read(&format!("{top}/{top} from A.md")).as_deref(),
            Some("A's note")
        );
        assert_eq!(
            device.read(&format!("{top}/{top} from B.md")).as_deref(),
            Some("B's note")
        );
    }
    finish(a, b, &top, &[&top], "after both wrote into one new folder").await;
}
