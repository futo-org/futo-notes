use super::*;

/// A folder swapped between two writes of one batch holds only the second; a
/// saved mapping for the first would read as a local delete next push.
#[tokio::test]
async fn a_note_written_into_a_folder_swapped_away_mid_batch_is_not_mapped() {
    const KEY: [u8; 32] = [5; 32];
    let server = MockServer::start().await;
    let root = TempRoot::new();
    let swapped_away = root.path().with_extension("swapped-away");
    let first = e2ee::aes_gcm_encrypt(&KEY, &e2ee::pack_note_v2("first.md", "one")).unwrap();
    let second = e2ee::aes_gcm_encrypt(&KEY, &e2ee::pack_note_v2("second.md", "two")).unwrap();
    Mock::given(method("GET"))
        .and(path("/api/collections/collection/objects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "objects": [
                {"id":"o1","version":1,"change_seq":1,"blob_key":"b1","size_bytes":first.len(),"updated_at":""},
                {"id":"o2","version":1,"change_seq":2,"blob_key":"b2","size_bytes":second.len(),"updated_at":""}
            ]
        })))
        .mount(&server)
        .await;
    let mut batch = batch_frame("b1", &first);
    batch.extend(batch_frame("b2", &second));
    Mock::given(method("POST"))
        .and(path("/api/blobs/batch"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(batch))
        .mount(&server)
        .await;
    let folder = root.path().to_owned();
    let away = swapped_away.clone();
    let swap_before_the_second_write = move |name: &str| {
        if name == "second.md" {
            std::fs::rename(&folder, &away).unwrap();
            std::fs::create_dir(&folder).unwrap();
        }
    };

    let state = connected_state(&server, KEY);
    let pulled = pull(
        &state,
        root.path(),
        0,
        &|_| {},
        &swap_before_the_second_write,
    )
    .await;
    let _ = std::fs::remove_dir_all(&swapped_away);

    let (_, next) = pulled.unwrap();
    let saved = checkpoint::load(root.path(), "collection");
    assert!(root.path().join("second.md").exists());
    assert_eq!(saved.object_map.keys().collect::<Vec<_>>(), ["second.md"]);
    assert_eq!(next.object_map.keys().collect::<Vec<_>>(), ["second.md"]);
    assert_eq!(next.pull_cursor, 0);
}
