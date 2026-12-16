//! Folder push: the adoption gate and a replayed create.

use super::*;

/// Before adoption, a recorded folder missing here is never a delete and a
/// local folder is never recorded: the device may not yet know the server's
/// records for it.
#[tokio::test]
async fn push_sends_no_folder_change_before_adoption() {
    let root = TempRoot::new();
    root.dir("Local only");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    let mut folders = recorded(&[("Missing here", "r1")]);
    folders.adopted = false;
    let mut state = state(folders);
    state.base_url = server.uri();

    let (summary, next) = crate::sync::push(&state, root.path(), &|_| {}, &no_pre)
        .await
        .unwrap();

    server.verify().await;
    assert!(summary.failures.is_empty());
    assert!(next.folders.records.contains_key("Missing here"));
    assert!(next.folders.pending.is_empty());
}

/// A create replayed after a crash, which a peer deleted in between: the
/// server answers with the deleted record. That delete is the newer change,
/// so the folder goes here too instead of being recorded again.
#[tokio::test]
async fn a_replayed_create_a_peer_since_deleted_removes_the_folder() {
    let root = TempRoot::new();
    root.dir("Deleted by a peer");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "object": {
                "id": "r1",
                "version": 2,
                "change_seq": 9,
                "deleted": true,
                "updated_at": "2026-11-19T00:00:00Z",
            },
            "collectionVersion": 9,
            "replayed": true,
        })))
        .expect(1)
        .mount(&server)
        .await;
    let mut folders = FolderState::adopted_for_tests();
    folders
        .pending
        .insert("Deleted by a peer".into(), "mutation-1".into());
    let mut state = state(folders);
    state.base_url = server.uri();

    let (summary, next) = crate::sync::push(&state, root.path(), &|_| {}, &no_pre)
        .await
        .unwrap();

    server.verify().await;
    assert!(summary.failures.is_empty(), "{:?}", summary.failures);
    assert!(!root.exists("Deleted by a peer"));
    assert!(next.folders.records.is_empty());
    assert!(next.folders.pending.is_empty());
}

/// A tree deleted here reaches the server child first. A peer that pulls
/// between two of the deletes then never sees a parent gone while its child
/// lives, which it would keep (content wins) and record again: the deleted
/// folder coming back, empty, on every device.
#[tokio::test]
async fn a_deleted_tree_is_deleted_on_the_server_deepest_folder_first() {
    let root = TempRoot::new();
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let mut state = state(recorded(&[
        ("Top", "top"),
        ("Top/Mid", "mid"),
        ("Top/Mid/Leaf", "leaf"),
        ("Another", "another"),
    ]));
    state.base_url = server.uri();

    let (summary, next) = crate::sync::push(&state, root.path(), &|_| {}, &no_pre)
        .await
        .unwrap();

    assert!(summary.failures.is_empty(), "{:?}", summary.failures);
    assert!(next.folders.records.is_empty());
    let order: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.method.as_str() == "DELETE")
        .filter_map(|request| request.url.path().rsplit('/').next().map(str::to_owned))
        .collect();
    let at = |id: &str| order.iter().position(|seen| seen == id).unwrap();
    assert_eq!(order.len(), 4, "{order:?}");
    assert!(at("leaf") < at("mid") && at("mid") < at("top"), "{order:?}");
}

/// The vault folder replaced by an empty directory after the checkpoint was
/// saved: every recorded folder reads as gone, but nobody deleted them. The
/// note deletes refuse this (`require_folder_checkpoint`); so must the folder
/// record deletes, or peers remove every folder.
#[tokio::test]
async fn a_vault_folder_swapped_before_the_scan_sends_no_folder_delete() {
    let root = TempRoot::new();
    root.dir("Kept");
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let mut state = state(recorded(&[("Kept", "kept")]));
    state.base_url = server.uri();
    crate::checkpoint::save(root.path(), &mut state).unwrap();
    let vault = root.path().to_owned();
    crate::sync::push::scan_hook::on_scan(move |point| {
        if point == "before" {
            std::fs::remove_dir_all(&vault).unwrap();
            std::fs::create_dir(&vault).unwrap();
        }
    });

    let result = crate::sync::push(&state, root.path(), &|_| {}, &no_pre).await;
    crate::sync::push::scan_hook::clear();

    let (_, next) = result.unwrap();
    server.verify().await;
    assert!(next.folders.records.contains_key("Kept"));
}
