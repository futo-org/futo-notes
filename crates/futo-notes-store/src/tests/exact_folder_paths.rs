use super::*;

const LOOKALIKE: &str = " Projects";

fn lookalike_vault(root: &TestRoot) -> LocalNoteStore {
    let store = store(root);
    store.write("Projects/Keep", "keep", None).unwrap();
    store.write(" Projects/Target", "target", None).unwrap();
    store
}

fn assert_lookalike_untouched(store: &LocalNoteStore) {
    assert_eq!(store.read("Projects/Keep").unwrap(), "keep");
}

#[test]
fn deleting_a_folder_and_its_notes_deletes_that_exact_folder() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);

    let mutation = store.delete_folder_and_notes(LOOKALIKE).unwrap();

    assert_eq!(mutation.removed, [" Projects/Target"]);
    assert!(!store.exists(" Projects/Target"));
    assert_lookalike_untouched(&store);
}

#[test]
fn deleting_a_folder_moves_up_the_notes_of_that_exact_folder() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);

    store.delete_folder(LOOKALIKE).unwrap();

    assert_eq!(store.read("Target").unwrap(), "target");
    assert!(!root.0.join(LOOKALIKE).exists());
    assert_lookalike_untouched(&store);
}

#[test]
fn renaming_a_folder_renames_that_exact_folder() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);

    store.rename_folder(LOOKALIKE, "Renamed").unwrap();

    assert_eq!(store.read("Renamed/Target").unwrap(), "target");
    assert_lookalike_untouched(&store);
}

#[test]
fn a_renamed_folder_keeps_its_exact_parent_and_sanitizes_only_the_new_name() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);
    store.write(" Projects/Child/note", "child", None).unwrap();

    let mutation = store
        .rename_folder(" Projects/Child", " Projects/ Renamed ")
        .unwrap();

    assert_eq!(mutation.final_folder.as_deref(), Some(" Projects/Renamed"));
    assert_eq!(store.read(" Projects/Renamed/note").unwrap(), "child");
    assert!(!root.0.join("Projects/Renamed").exists());
}

#[test]
fn moving_a_folder_moves_that_exact_folder() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);
    store.create_folder("Archive").unwrap();

    let mutation = store.move_folder(LOOKALIKE, "Archive").unwrap();

    assert_eq!(mutation.final_folder.as_deref(), Some("Archive/ Projects"));
    assert_eq!(store.read("Archive/ Projects/Target").unwrap(), "target");
    assert_lookalike_untouched(&store);
}

#[test]
fn moving_a_folder_lands_in_that_exact_destination() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);
    store.write("Inbox/note", "inbox", None).unwrap();

    let mutation = store.move_folder("Inbox", LOOKALIKE).unwrap();

    assert_eq!(mutation.final_folder.as_deref(), Some(" Projects/Inbox"));
    assert_eq!(store.read(" Projects/Inbox/note").unwrap(), "inbox");
    assert!(!root.0.join("Projects/Inbox").exists());
}

#[test]
fn a_created_folder_keeps_its_exact_parent_and_sanitizes_only_the_new_name() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);

    store.create_folder(" Projects/ New ").unwrap();

    assert!(root.0.join(" Projects/New").is_dir());
    assert!(!root.0.join("Projects/New").exists());
}

#[test]
fn moving_a_note_lands_in_that_exact_folder() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);
    store.write("loose", "loose", None).unwrap();

    let mutation = store.move_note("loose", LOOKALIKE).unwrap();

    assert_eq!(mutation.final_id.as_deref(), Some(" Projects/loose"));
    assert_eq!(store.read(" Projects/loose").unwrap(), "loose");
    assert!(!store.exists("Projects/loose"));
}

#[test]
fn moving_an_editor_draft_keeps_the_exact_folder_and_title() {
    let root = TestRoot::new();
    let store = lookalike_vault(&root);
    store.write(" loose", "base", None).unwrap();

    let mutation = store
        .move_draft(" loose", LOOKALIKE, "base", "draft")
        .unwrap();

    assert_eq!(mutation.final_id.as_deref(), Some(" Projects/ loose"));
    assert_eq!(store.read(" Projects/ loose").unwrap(), "draft");
    assert!(!store.exists("Projects/loose"));
}

#[test]
fn creating_a_note_in_a_hidden_folder_fails() {
    let root = TestRoot::new();
    let store = store(&root);

    assert!(store.create(".Drafts", "Plan", "plan").is_err());
    assert!(!root.0.join(".Drafts").exists());
}

#[test]
fn moving_a_note_into_a_hidden_folder_fails() {
    let root = TestRoot::new();
    let store = store(&root);
    store.write("Plan", "plan", None).unwrap();

    assert!(store.move_note("Plan", ".Drafts").is_err());
    assert_eq!(store.read("Plan").unwrap(), "plan");
}

#[test]
fn saving_a_new_note_in_a_hidden_folder_fails() {
    let root = TestRoot::new();
    let store = store(&root);

    assert!(store
        .save_unattached(None, ".Drafts/Plan", "plan", None)
        .is_err());
    assert!(!root.0.join(".Drafts").exists());
}
