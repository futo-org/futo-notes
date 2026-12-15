use super::*;

#[test]
fn a_non_positive_timestamp_never_stamps_the_file_to_1970() {
    let root = tempfile::tempdir().unwrap();
    write_atomic(root.path(), "note.md", b"body").unwrap();
    let path = root.path().join("note.md");
    crate::files::set_file_mtime_ms(&path, 1_700_000_000_000).unwrap();

    set_mtime_ms(root.path(), "note.md", 0).unwrap();

    let metadata = std::fs::metadata(&path).unwrap();
    assert_eq!(crate::files::file_mtime_ms(&metadata), 1_700_000_000_000);
}

#[test]
fn write_reports_directory_sync_failure() {
    let root = tempfile::tempdir().unwrap();
    platform::fail_directory_sync_on_call(1);

    let error = write_atomic(root.path(), "note.md", b"body").unwrap_err();

    assert!(error.contains("sync directory after write"));
}

#[test]
fn write_syncs_each_parent_entry_before_using_it() {
    let root = tempfile::tempdir().unwrap();
    platform::fail_directory_sync_on_call(1);

    let first_error = write_atomic(root.path(), "folder/note.md", b"body").unwrap_err();

    assert!(first_error.contains("sync parent directory before mutation"));
    assert!(root.path().join("folder").is_dir());
    assert!(!root.path().join("folder/note.md").exists());

    platform::fail_directory_sync_on_call(1);
    let retry_error = write_atomic(root.path(), "folder/note.md", b"body").unwrap_err();

    assert!(retry_error.contains("sync parent directory before mutation"));
    assert!(!root.path().join("folder/note.md").exists());

    platform::fail_directory_sync_on_call(2);
    let nested_error = write_atomic(root.path(), "folder/nested/note.md", b"body").unwrap_err();

    assert!(nested_error.contains("sync parent directory before mutation"));
    assert!(root.path().join("folder/nested").is_dir());
    assert!(!root.path().join("folder/nested/note.md").exists());
}

#[test]
fn remove_reports_directory_sync_failure() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("note.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(1);

    let error = remove(root.path(), "note.md").unwrap_err();

    assert!(error.contains("sync directory after remove"));
}

#[test]
fn remove_retry_resyncs_when_the_leaf_is_already_absent() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("note.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(1);
    remove(root.path(), "note.md").unwrap_err();
    platform::fail_directory_sync_on_call(1);

    let error = remove(root.path(), "note.md").unwrap_err();

    assert!(error.contains("sync directory after remove"));
}

#[test]
fn absent_inspection_resyncs_before_callers_trust_the_missing_leaf() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("note.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(1);
    remove(root.path(), "note.md").unwrap_err();
    platform::fail_directory_sync_on_call(1);

    let error = exists(root.path(), "note.md").unwrap_err();

    assert!(error.contains("sync directory before trusting absent path"));
}

#[test]
fn path_text_cannot_turn_a_non_missing_parent_error_into_not_found() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("No such file or directory"),
        "not a directory",
    )
    .unwrap();
    let relative = "No such file or directory/note.md";

    assert!(remove(root.path(), relative).is_err());
    assert!(exists(root.path(), relative).is_err());
    assert!(rename(root.path(), relative, "destination.md").is_err());
}

#[test]
fn rename_reports_destination_directory_sync_failure() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("source")).unwrap();
    std::fs::create_dir(root.path().join("destination")).unwrap();
    std::fs::write(root.path().join("source/note.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(3);

    let error = rename(root.path(), "source/note.md", "destination/note.md").unwrap_err();

    assert!(error.contains("sync destination directory after rename"));
}

#[test]
fn rename_retry_resyncs_when_only_the_destination_remains() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("source.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(1);
    rename(root.path(), "source.md", "destination.md").unwrap_err();
    platform::fail_directory_sync_on_call(1);

    let error = rename(root.path(), "source.md", "destination.md").unwrap_err();

    assert!(error.contains("sync source directory after rename"));
}

#[test]
fn local_moves_report_committed_identity_when_directory_sync_fails() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("old.md"), "body").unwrap();
    platform::fail_directory_sync_on_call(1);
    assert!(move_no_replace(root.path(), "old.md", "new.md").unwrap());
    assert!(!root.path().join("old.md").exists());
    assert_eq!(read(root.path(), "new.md").unwrap(), b"body");
    platform::fail_directory_sync_on_call(1);
    rename_case(root.path(), "new.md", "NEW.md").unwrap();
    assert_eq!(read(root.path(), "NEW.md").unwrap(), b"body");
}

#[test]
fn local_create_preserves_best_effort_directory_sync() {
    let root = tempfile::tempdir().unwrap();
    platform::fail_directory_sync_on_call(1);
    assert!(create_new(root.path(), "note.md", b"created").unwrap());
    assert_eq!(read(root.path(), "note.md").unwrap(), b"created");
}

/// A save is acknowledged as durable, so a directory fsync that failed must
/// fail it: the editor keeps the draft and writes again.
#[test]
fn local_write_reports_directory_sync_failure() {
    let root = tempfile::tempdir().unwrap();
    platform::fail_directory_sync_on_call(1);

    let error = write_atomic_local(root.path(), "note.md", b"edited").unwrap_err();

    // Distinct from a failed write: the bytes are installed, and the caller has
    // to treat the note as changed.
    assert!(matches!(&error, WriteError::InstalledNotDurable(message)
        if message.contains("sync directory after write")));
    // The bytes landed, so a retry is a plain rewrite.
    assert_eq!(read(root.path(), "note.md").unwrap(), b"edited");
    write_atomic_local(root.path(), "note.md", b"edited").unwrap();
    platform::fail_directory_sync_on_call(1);
    write_atomic_local_in_existing_parent(root.path(), "note.md", b"again").unwrap_err();
}

#[test]
fn descriptor_copy_fallback_keeps_collision_and_timestamp_contract() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("old.md"), "draft").unwrap();
    set_mtime_ms(root.path(), "old.md", 1_700_000_123_000).unwrap();
    platform::force_copy();
    assert!(move_no_replace(root.path(), "old.md", "new.md").unwrap());
    assert_eq!(read(root.path(), "new.md").unwrap(), b"draft");
    let modified = std::fs::metadata(root.path().join("new.md"))
        .unwrap()
        .modified()
        .unwrap();
    let seconds = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(seconds, 1_700_000_123);
    platform::force_copy();
    assert!(!create_new(root.path(), "new.md", b"competing draft").unwrap());
    assert_eq!(read(root.path(), "new.md").unwrap(), b"draft");
    platform::force_copy();
    assert!(create_new(root.path(), "second.md", b"new draft").unwrap());
    assert_eq!(read(root.path(), "second.md").unwrap(), b"new draft");
}

#[test]
fn parked_backup_fallback_cleans_up_and_recovers_interruption() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("note.md"), "original").unwrap();
    platform::force_backup(false);
    platform::fail_directory_sync_on_call(1);
    write_atomic_local(root.path(), "note.md", b"edited").unwrap();
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    platform::force_backup(true);
    assert!(write_atomic_local(root.path(), "note.md", b"interrupted").is_err());
    let _ = crate::files::parked_backup::recover_parked_backups(root.path());
    assert_eq!(read(root.path(), "note.md").unwrap(), b"edited");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn native_recursive_delete_does_not_follow_links() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("keep.md"), "outside").unwrap();
    create_dir(root.path(), "folder").unwrap();
    symlink(outside.path(), root.path().join("folder/link")).unwrap();
    remove_dir(root.path(), "folder", true).unwrap();
    assert_eq!(
        std::fs::read_to_string(outside.path().join("keep.md")).unwrap(),
        "outside"
    );
    symlink(outside.path(), root.path().join("link")).unwrap();
    assert!(create_dir(root.path(), "link/created").is_err());
    assert!(remove_dir(root.path(), "link", true).is_err());
    clear(root.path()).unwrap();
    assert!(outside.path().join("keep.md").exists());
}

#[test]
fn relative_name_is_the_name_that_resolves_back_to_the_path() {
    let root = Path::new("/vault");
    assert_eq!(
        relative_name(root, &root.join("Folder").join("note.md")).as_deref(),
        Some("Folder/note.md")
    );
    assert_eq!(relative_name(root, Path::new("/elsewhere/note.md")), None);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(
            relative_name(root, &root.join("a\\b.md")).as_deref(),
            Some("a\\b.md")
        );
        let latin1 = root.join(std::ffi::OsStr::from_bytes(b"caf\xe9.md"));
        assert_eq!(relative_name(root, &latin1), None);
    }
}

#[test]
fn comparing_with_a_pipe_never_waits_for_a_writer() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("Inbox")).unwrap();
    let pipe = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(
        root.path().join("pipe").as_os_str(),
    ))
    .unwrap();
    // SAFETY: `pipe` is a valid NUL-terminated path that outlives the call.
    let made = unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo: {}", std::io::Error::last_os_error());
    let (sender, receiver) = std::sync::mpsc::channel();
    let vault = root.path().to_owned();

    std::thread::spawn(move || sender.send(same_file(&vault, "Inbox", "pipe")));

    let compared = receiver.recv_timeout(std::time::Duration::from_secs(5));
    assert_eq!(compared, Ok(false));
}
