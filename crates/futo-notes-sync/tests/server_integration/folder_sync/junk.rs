//! What a peer's folder delete removes and what it leaves, and when.

use super::*;

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn os_junk_files_do_not_keep_a_deleted_folder_alive() {
    let server = server();
    let top = common::unique("folder-delete-junk");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;
    for junk in [
        ".DS_Store",
        "._Icon",
        "Thumbs.db",
        "desktop.ini",
        ".directory",
    ] {
        std::fs::write(b.vault.join(&top).join(junk), b"os metadata").expect("write junk");
    }

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete").await;

    finish(a, b, &top, &[], "after a delete, with OS junk on B").await;
}

/// 2A: content wins. A file sync never carries is still the user's, so the
/// folder holding it stays and comes back on the deleting device.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_file_sync_does_not_carry_keeps_a_deleted_folder() {
    let server = server();
    let top = common::unique("folder-delete-pdf");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;
    let pdf = format!("{top}/report.pdf");
    std::fs::write(b.vault.join(&pdf), b"%PDF-1.7 user data").expect("write pdf");

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync("B pulls the delete and keeps the folder").await;
    b.sync("B records the folder again").await;
    a.sync("A gets the folder back").await;

    assert_eq!(b.read(&pdf).as_deref(), Some("%PDF-1.7 user data"));
    finish(
        a,
        b,
        &top,
        &[&top],
        "after a delete of a folder holding a PDF",
    )
    .await;
}

/// The folder removal happens while the pull is applied, not in the shell's
/// later projection: a shell killed between the two still converges.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_folder_delete_survives_a_shell_that_missed_the_projection() {
    let server = server();
    let top = common::unique("folder-delete-no-projection");
    let (mut a, mut b) = pair_sharing_folder(&server, &top).await;

    a.store.delete_folder(&top).expect("A deletes the folder");
    a.sync("A pushes the delete").await;
    b.sync_only("B pulls the delete; the app dies before projecting it")
        .await;
    b.store = LocalNoteStore::new(b.vault.clone());

    finish(a, b, &top, &[], "after a missed projection and a relaunch").await;
}
