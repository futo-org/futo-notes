//! Record names, the compatibility contract, junk, and the folder scan.

use super::*;

#[test]
fn a_record_name_round_trips_to_its_folder() {
    for folder in ["Projects", "Projects/Plans", "a/b/c", "with space"] {
        assert_eq!(
            parse_record_name(&record_name(folder)),
            RecordName::Folder(folder.to_owned())
        );
    }
}

#[test]
fn notes_and_images_are_not_records() {
    for name in [
        "note.md",
        "Projects/note.md",
        "pic.png",
        "Projects/.futo-folder.md",
    ] {
        assert_eq!(parse_record_name(name), RecordName::NotARecord, "{name}");
    }
}

#[test]
fn a_record_naming_no_safe_visible_folder_is_unusable() {
    for name in [
        ".futo-folder",
        ".hidden/.futo-folder",
        "a/.hidden/.futo-folder",
        "a/../b/.futo-folder",
        "a//b/.futo-folder",
        "/a/.futo-folder",
        "a\\b/.futo-folder",
    ] {
        assert_eq!(parse_record_name(name), RecordName::Unusable, "{name}");
    }
}

/// The compatibility contract: a client from before folder records ignores a
/// record silently — never writes it, never reports it as a failure.
#[test]
fn a_client_without_folder_records_ignores_a_record_silently() {
    assert_eq!(
        classify_incoming_sync_path(&record_name("Projects/Plans")),
        IncomingSyncPath::Ignore(IGNORE_NOT_A_NOTE)
    );
}

#[test]
fn only_visible_exactly_portable_folders_are_recorded() {
    for folder in ["Projects", "Projects/Plans", "a b/c"] {
        assert!(is_recordable(folder), "{folder}");
    }
    for folder in ["", ".git", "a/.obsidian", "a\\b", "CON", "a/aux"] {
        assert!(!is_recordable(folder), "{folder}");
    }
}

#[test]
fn os_junk_is_recognised_and_user_files_are_not() {
    for name in [
        ".DS_Store",
        "._note.md",
        "Thumbs.db",
        "thumbs.db",
        "desktop.ini",
        "Desktop.ini",
        ".directory",
        "ehthumbs.db",
    ] {
        assert!(is_junk(name), "{name}");
    }
    for name in [
        "note.md",
        "report.pdf",
        ".hidden",
        ".obsidian",
        "Thumbs.db.bak",
    ] {
        assert!(!is_junk(name), "{name}");
    }
}
#[test]
fn the_vault_scan_reports_every_visible_folder_and_no_other() {
    let root = TempRoot::new();
    for folder in [
        "Projects/Plans",
        "Empty",
        ".obsidian/plugins",
        "Visible/.hidden",
    ] {
        root.dir(folder);
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path().join("Projects"), root.path().join("Linked")).unwrap();

    let scan = crate::sync::vault::local_scan(root.path()).unwrap();

    assert_eq!(
        scan.folders.into_iter().collect::<Vec<_>>(),
        ["Empty", "Projects", "Projects/Plans", "Visible"]
    );
}
