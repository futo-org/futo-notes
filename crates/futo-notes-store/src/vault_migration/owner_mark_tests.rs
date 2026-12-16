//! The owner mark (`futo_notes_core::files::folder_owner`) on a migrated copy.

use super::*;

fn scratch(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "futo-owner-mark-{label}-{}-{}",
        std::process::id(),
        futo_notes_core::files::now_ms()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn stage(source: &Path, destination: &Path) {
    super::stage(
        VaultCopySource {
            root: source,
            adopted: false,
        },
        destination,
        true,
        false,
    )
    .unwrap();
}

/// A development build marks the verified copy as its own before the source is
/// removed, so a restart can reopen its only copy; that mark is not a change.
#[test]
fn finalize_accepts_a_destination_carrying_only_the_owner_mark_extra() {
    let root = scratch("mark");
    let source = root.join("source");
    let destination = root.join("destination");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("note.md"), "body").unwrap();

    stage(&source, &destination);
    futo_notes_core::files::folder_owner::claim_folder("com.futo.notes.dev", &destination).unwrap();
    assert!(destination
        .join(futo_notes_core::files::folder_owner::OWNER_MARKER_FILE)
        .is_file());

    assert_eq!(
        finalize(
            VaultCopySource {
                root: &source,
                adopted: false
            },
            &destination,
            true,
            true
        )
        .unwrap(),
        VaultMigrationFinalization::Finalized
    );
    assert!(!source.exists());
    assert!(destination.join("note.md").exists());

    // Any other extra file is still a change.
    let source = root.join("source2");
    let destination = root.join("destination2");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("note.md"), "body").unwrap();
    stage(&source, &destination);
    fs::write(destination.join("stray.md"), "x").unwrap();
    assert_eq!(
        finalize(
            VaultCopySource {
                root: &source,
                adopted: false
            },
            &destination,
            true,
            true
        )
        .unwrap(),
        VaultMigrationFinalization::DestinationChanged
    );
}
