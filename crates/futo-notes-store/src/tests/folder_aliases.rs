use std::cell::Cell;

use super::*;

const ALIAS: &str = "projects";

/// On a case-insensitive volume (the macOS and Windows test jobs) `projects`
/// resolves to the `Projects` folder; on a case-sensitive one it names no
/// folder. Either way the store must treat it as naming no folder.
fn aliased_vault(root: &TestRoot) -> LocalNoteStore {
    let store = store(root);
    store.write("Projects/Keep", "keep", None).unwrap();
    store
}

#[test]
fn deleting_a_folder_by_its_alias_leaves_the_folder_alone() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);
    let removed_tree = Cell::new(false);

    store
        .delete_folder_with(ALIAS, |_| {
            removed_tree.set(true);
            Ok(())
        })
        .unwrap();

    assert!(!removed_tree.get());
    assert_eq!(store.read("Projects/Keep").unwrap(), "keep");
}

#[test]
fn deleting_notes_by_a_folder_alias_leaves_the_folder_alone() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);

    let mutation = store.delete_folder_and_notes(ALIAS).unwrap();

    assert!(mutation.removed.is_empty());
    assert_eq!(store.read("Projects/Keep").unwrap(), "keep");
}

#[test]
fn renaming_a_folder_by_its_alias_fails() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);

    assert_eq!(
        store.rename_folder(ALIAS, "Renamed").unwrap_err(),
        "source folder does not exist"
    );
    assert_eq!(store.read("Projects/Keep").unwrap(), "keep");
}

#[test]
fn renaming_a_folder_into_an_aliased_parent_fails() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);
    store.write("Projects/Sub/note", "sub", None).unwrap();

    assert_eq!(
        store
            .rename_folder("Projects/Sub", "projects/Renamed")
            .unwrap_err(),
        "destination folder does not exist"
    );
    assert_eq!(store.read("Projects/Sub/note").unwrap(), "sub");
}

#[test]
fn moving_a_folder_into_its_own_alias_fails() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);

    assert_eq!(
        store.move_folder("Projects", ALIAS).unwrap_err(),
        "destination folder does not exist"
    );
    assert_eq!(store.read("Projects/Keep").unwrap(), "keep");
    assert_eq!(store.snapshot().unwrap().folders, ["Projects"]);
}

#[test]
fn a_case_only_rename_renames_the_folder() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);

    let mutation = store.rename_folder("Projects", ALIAS).unwrap();

    assert_eq!(mutation.final_folder.as_deref(), Some(ALIAS));
    assert!(mutation.warnings.is_empty());
    assert_eq!(store.read("projects/Keep").unwrap(), "keep");
    assert_eq!(store.snapshot().unwrap().folders, [ALIAS]);
}

/// What a desktop delete would send to the trash with the removed tree.
fn files_left_in(tree: &std::path::Path) -> Vec<String> {
    walkdir::WalkDir::new(tree)
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn deleting_a_folder_numbers_a_subfolder_with_its_own_name() {
    for twin in ["Projects", ALIAS] {
        let root = TestRoot::new();
        let store = store(&root);
        store
            .write(&format!("Projects/{twin}/Keep"), "keep", None)
            .unwrap();
        std::fs::write(root.0.join(format!("Projects/{twin}/photo.png")), b"image").unwrap();
        let trashed = std::cell::RefCell::new(Vec::new());

        let mutation = store
            .delete_folder_with("Projects", |tree| {
                *trashed.borrow_mut() = files_left_in(tree);
                Ok(())
            })
            .unwrap();

        assert!(
            trashed.borrow().is_empty(),
            "{twin}: {:?}",
            trashed.borrow()
        );
        assert_eq!(mutation.renamed[0].to, format!("{twin}-2/Keep"));
        assert_eq!(store.read(&format!("{twin}-2/Keep")).unwrap(), "keep");
        assert_eq!(
            std::fs::read(root.0.join(format!("{twin}-2/photo.png"))).unwrap(),
            b"image"
        );
    }
}

#[test]
fn a_numbered_subfolder_takes_the_first_free_number() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);
    store
        .write("Projects/projects/Keep", "moved", None)
        .unwrap();
    store
        .write("projects-2/Existing", "existing", None)
        .unwrap();

    store.delete_folder("Projects").unwrap();

    assert_eq!(store.read("projects-3/Keep").unwrap(), "moved");
    assert_eq!(store.read("projects-2/Existing").unwrap(), "existing");
    assert_eq!(
        store.snapshot().unwrap().folders,
        ["projects-2", "projects-3"]
    );
}

#[test]
fn a_subfolder_the_volume_resolves_to_the_deleted_folder_leaves_it() {
    // Linux case-folding ignores U+200B; a volume that does not names another folder.
    let root = TestRoot::new();
    let store = store(&root);
    store
        .write("Projects/Projects\u{200B}/Keep", "keep", None)
        .unwrap();
    let notes_trashed = Cell::new(None);

    let mutation = store
        .delete_folder_with("Projects", |tree| {
            let notes = files_left_in(tree)
                .into_iter()
                .filter(|name| name.ends_with(".md"));
            notes_trashed.set(Some(notes.count()));
            Ok(())
        })
        .unwrap();

    assert_eq!(notes_trashed.get(), Some(0));
    assert_eq!(store.read(&mutation.renamed[0].to).unwrap(), "keep");
}

#[test]
fn deleting_a_folder_and_its_notes_moves_a_numbered_subfolders_files() {
    let root = TestRoot::new();
    let store = aliased_vault(&root);
    std::fs::create_dir_all(root.0.join("Projects/projects")).unwrap();
    std::fs::write(root.0.join("Projects/projects/photo.png"), b"image").unwrap();

    store.delete_folder_and_notes("Projects").unwrap();

    assert_eq!(
        std::fs::read(root.0.join("projects-2/photo.png")).unwrap(),
        b"image"
    );
    assert!(!root.0.join("Projects").exists());
}

#[test]
fn a_numbered_subfolder_holding_only_notes_lets_the_delete_finish() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Projects/Keep", "keep", None).unwrap();
    std::fs::write(root.0.join("Projects/photo.png"), b"image").unwrap();

    let mutation = store.delete_folder("Projects").unwrap();

    assert_eq!(mutation.warnings, Vec::<String>::new());
    assert_eq!(store.read("Projects-2/Keep").unwrap(), "keep");
    assert_eq!(std::fs::read(root.0.join("photo.png")).unwrap(), b"image");
    assert!(!root.0.join("Projects").exists());
}

#[test]
fn a_numbered_subfolder_skips_a_file_with_that_name() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Projects/Keep", "keep", None).unwrap();
    std::fs::write(root.0.join("Projects-2"), b"file").unwrap();

    store.delete_folder("Projects").unwrap();

    assert_eq!(store.read("Projects-3/Keep").unwrap(), "keep");
    assert_eq!(std::fs::read(root.0.join("Projects-2")).unwrap(), b"file");
}

#[test]
fn a_numbered_subfolder_skips_a_folder_the_volume_resolves_to_that_name() {
    // Linux case-folding ignores U+200B; a volume that does not leaves `Projects-2` free.
    for occupant in [
        "Projects\u{200B}-2/Other",
        "Projects/Projects\u{200B}-2/Other",
    ] {
        let root = TestRoot::new();
        let store = store(&root);
        store.write("Projects/Projects/Keep", "keep", None).unwrap();
        store.write(occupant, "other", None).unwrap();

        let mutation = store.delete_folder("Projects").unwrap();

        let folders = store.snapshot().unwrap().folders;
        for renamed in &mutation.renamed {
            let (folder, _) = split_id(&renamed.to);
            assert!(
                folders.contains(&folder),
                "{occupant}: {folder} not in {folders:?}"
            );
        }
        assert!(mutation
            .renamed
            .iter()
            .any(|renamed| store.read(&renamed.to).unwrap() == "keep"));
    }
}

#[test]
fn a_subfolder_whose_numbered_name_is_too_long_stops_the_delete() {
    let long = "a".repeat(200);
    let root = TestRoot::new();
    let store = store(&root);
    store
        .write(&format!("{long}/{long}/Keep"), "keep", None)
        .unwrap();

    assert!(store
        .delete_folder(&long)
        .unwrap_err()
        .starts_with("cannot number subfolder"));
    assert_eq!(store.read(&format!("{long}/{long}/Keep")).unwrap(), "keep");
}

#[test]
fn deleting_a_long_named_folder_and_its_notes_needs_no_number_for_a_note_only_subfolder() {
    let long = "a".repeat(200);
    let root = TestRoot::new();
    let store = store(&root);
    store
        .write(&format!("{long}/{long}/Keep"), "keep", None)
        .unwrap();

    let mutation = store.delete_folder_and_notes(&long).unwrap();

    assert_eq!(mutation.warnings, Vec::<String>::new());
    assert!(!root.0.join(&long).exists());
}

#[cfg(unix)]
#[test]
fn a_numbered_subfolder_moves_up_whole() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Projects/Keep", "keep", None).unwrap();
    std::fs::write(root.0.join("Projects/Projects/photo.png"), b"image").unwrap();
    std::fs::create_dir(root.0.join("Projects/Projects/Empty")).unwrap();
    std::os::unix::fs::symlink("/", root.0.join("Projects/Projects/link")).unwrap();

    let mutation = store.delete_folder("Projects").unwrap();

    assert_eq!(mutation.warnings, Vec::<String>::new());
    assert_eq!(store.read("Projects-2/Keep").unwrap(), "keep");
    assert_eq!(
        std::fs::read(root.0.join("Projects-2/photo.png")).unwrap(),
        b"image"
    );
    assert!(root.0.join("Projects-2/Empty").is_dir());
    assert!(root.0.join("Projects-2/link").is_symlink());
    assert!(!root.0.join("Projects").exists());
}

#[test]
fn a_failed_delete_leaves_a_numbered_subfolder_in_place() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Projects/Keep", "keep", None).unwrap();
    store.write("Projects/Other", "other", None).unwrap();
    std::fs::create_dir(root.0.join("Other.md")).unwrap();

    store.delete_folder("Projects").unwrap_err();

    assert_eq!(store.read("Projects/Projects/Keep").unwrap(), "keep");
    assert!(!root.0.join("Projects-2").exists());
}

#[test]
fn deleting_a_folder_reports_relinked_notes_by_their_final_ids() {
    let root = TestRoot::new();
    let store = store(&root);
    store
        .write("Projects/Projects/Keep", "see [[Projects/Other]]", None)
        .unwrap();
    store.write("Projects/Other", "other", None).unwrap();
    store
        .write("Projects/Index", "see [[Projects/Projects/Keep]]", None)
        .unwrap();

    let mutation = store.delete_folder("Projects").unwrap();

    assert_eq!(mutation.relinked, ["Index", "Projects-2/Keep"]);
    assert_eq!(store.read("Index").unwrap(), "see [[Projects-2/Keep]]");
    assert_eq!(store.read("Projects-2/Keep").unwrap(), "see [[Other]]");
}

#[test]
fn a_numbered_subfolder_takes_no_link_from_a_moved_note() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Projects/A", "twin", None).unwrap();
    store
        .write("Projects/Sub/Projects-2/A", "deep", None)
        .unwrap();
    store
        .write("Outside", "[[Projects/Projects/A]] [[Projects-2/A]]", None)
        .unwrap();

    store.delete_folder("Projects").unwrap();

    assert_eq!(
        store.read("Outside").unwrap(),
        "[[Projects-2/A]] [[Sub/Projects-2/A]]"
    );
}

#[test]
fn deleting_a_folder_and_its_notes_reports_a_note_its_numbered_subfolder_carried() {
    struct WriteLateNote(std::path::PathBuf);
    impl BeforeWrite for WriteLateNote {
        fn before_write(&self, _: &[FileChange]) {
            std::fs::write(self.0.join("Projects/Projects/Late.md"), "late").unwrap();
        }
    }
    let root = TestRoot::new();
    store(&root)
        .write("Projects/Projects/Old", "old", None)
        .unwrap();
    let store =
        LocalNoteStore::with_before_write(root.0.clone(), Arc::new(WriteLateNote(root.0.clone())));

    let mutation = store.delete_folder_and_notes("Projects").unwrap();

    assert_eq!(
        mutation.removed,
        ["Projects/Projects/Old", "Projects/Projects/Late"]
    );
    assert_eq!(mutation.upserted[0].note.id, "Projects-2/Late");
}

#[test]
fn a_subfolder_that_cannot_move_up_whole_stops_the_delete() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Projects/Other", "other", None).unwrap();
    let long = root.0.join("Projects/Projects").join("b".repeat(201));
    std::fs::create_dir_all(&long).unwrap();
    std::fs::write(long.join("Keep.md"), "keep").unwrap();

    store.delete_folder("Projects").unwrap_err();

    assert_eq!(store.read("Projects/Other").unwrap(), "other");
    assert!(!root.0.join("Projects-2").exists());
}

#[test]
fn a_subfolder_too_deep_to_move_up_stops_the_delete() {
    let deep = (1..=9)
        .map(|level| format!("d{level}"))
        .collect::<Vec<_>>()
        .join("/");
    let folder = format!("{deep}/Projects");
    let root = TestRoot::new();
    let store = store(&root);
    store
        .write(&format!("{folder}/Other"), "other", None)
        .unwrap();
    std::fs::create_dir_all(root.0.join(&folder).join("Projects")).unwrap();
    std::fs::write(root.0.join(&folder).join("Projects/photo.png"), b"image").unwrap();

    store.delete_folder(&folder).unwrap_err();

    assert_eq!(store.read(&format!("{folder}/Other")).unwrap(), "other");
}
