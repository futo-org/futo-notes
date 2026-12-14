//! Codex's crash repros (rounds 4 and 5). Each once made undo after a kill change a note
//! that was no longer only the agent's. A recovered proposal now offers no Undo, so each
//! reports what landed and leaves every note exactly as it finds it.
use super::*;

/// Every note in the vault and its text.
fn vault_texts(root: &Path) -> Vec<(String, String)> {
    let mut notes: Vec<_> = walk(root, root);
    notes.sort();
    notes
}

fn walk(root: &Path, dir: &Path) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            notes.extend(walk(root, &path));
        } else if path.extension().is_some_and(|ext| ext == "md") {
            let id = path.strip_prefix(root).unwrap().with_extension("");
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            notes.push((id.to_string_lossy().into_owned(), text));
        }
    }
    notes
}

/// Reopens `snapshot`, checks the outcomes, and that undo is refused and changes no note.
async fn reopened_reports(
    root: &Path,
    snapshot: &str,
    expected: &[(String, String, RecoveredOutcome)],
) {
    let before = vault_texts(root);
    let reopened = reopen(root, snapshot);
    assert_eq!(outcomes(&reopened), expected);
    assert_no_undo(&reopened).await;
    assert_eq!(vault_texts(root), before);
}

// Codex round 4: renames landed; a note they relinked is put back by hand to an
// intermediate text.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_outside_edit_to_an_intermediate_text_is_left_alone() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "[[B]] [[C]]"), ("B", "bee"), ("C", "sea")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
                {"op": "rename", "id": "C", "title": "C2"},
            ]),
        )
        .await;
        write_note(dir.path(), "A2", "[[B2]] [[C]]");
        let all = [
            outcome("rename", "A", Applied),
            outcome("rename", "B", Applied),
            outcome("rename", "C", Applied),
        ];
        reopened_reports(dir.path(), saved.last().unwrap(), &all).await;
    })
    .await;
}

// Codex round 4: a link written outside before the apply is not the rename's doing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_written_outside_before_the_apply_is_left_alone() {
    within_20s(async {
        let (dir, saved) = applied_then_killed_with(
            &[("A", "aye"), ("B", "see [[A]]")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
            ]),
            |root| write_note(root, "B", "see [[A2]]"),
        )
        .await;
        // Killed after the first rename, with the second under way: a rename in progress is
        // always could-not-tell.
        let expected = [
            outcome("rename", "A", Applied),
            outcome("rename", "B", Uncertain),
        ];
        reopened_reports(dir.path(), &saved[1], &expected).await;
    })
    .await;
}

// Codex round 5 blocker 1: after the kill a new B, linking the new name, replaces the
// renamed one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replacement_note_at_an_old_name_is_left_alone() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "aye"), ("B", "see [[A]]")],
            &[],
            json!([
                {"op": "rename", "id": "A", "title": "A2"},
                {"op": "rename", "id": "B", "title": "B2"},
            ]),
        )
        .await;
        write_note(dir.path(), "B", "see [[A2]]");
        let both = [
            outcome("rename", "A", Applied),
            outcome("rename", "B", Applied),
        ];
        reopened_reports(dir.path(), saved.last().unwrap(), &both).await;
    })
    .await;
}

// Codex round 5 blocker 2: a created note the rename relinked is reverted by hand and the
// renamed note edited.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reverted_created_note_is_left_alone() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "aye")],
            &[],
            json!([
                {"op": "create", "title": "B", "content": "see [[A]]"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        write_note(dir.path(), "B", "see [[A]]");
        write_note(dir.path(), "A2", "aye, edited");
        let both = [
            outcome("create", "B", Applied),
            outcome("rename", "A", Applied),
        ];
        reopened_reports(dir.path(), saved.last().unwrap(), &both).await;
    })
    .await;
}

// Codex round 5 blocker 3: a created note replaced by one whose name differs only in case.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_whose_name_differs_only_in_case_is_left_alone() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[],
            &[],
            json!([{"op": "create", "title": "Draft", "content": ""}]),
        )
        .await;
        std::fs::remove_file(note_path(dir.path(), "Draft")).unwrap();
        write_note(dir.path(), "draft", "");
        let created = [outcome("create", "Draft", Applied)];
        reopened_reports(dir.path(), saved.last().unwrap(), &created).await;
    })
    .await;
}

// Codex round 5 major: killed after a rename relinked a created note but before the rename
// was recorded. The rename is could-not-tell; nothing is undone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rename_cut_off_after_relinking_is_could_not_tell() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "aye")],
            &[],
            json!([
                {"op": "create", "title": "B", "content": "see [[A]]"},
                {"op": "rename", "id": "A", "title": "A2"},
            ]),
        )
        .await;
        let expected = [
            outcome("create", "B", Applied),
            outcome("rename", "A", Uncertain),
        ];
        reopened_reports(dir.path(), &saved[1], &expected).await;
    })
    .await;
}

// Codex round 6: killed after a rename relinked a backlink but before it was recorded, then
// the note was moved back by hand. The rename is could-not-tell (a rename in progress always
// is), and the proposal does not go back to awaiting approval.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rename_moved_back_after_the_kill_is_could_not_tell_not_pending() {
    within_20s(async {
        let (dir, saved) = applied_then_killed(
            &[("A", "aye"), ("B", "see [[A]]")],
            &[],
            json!([{"op": "rename", "id": "A", "title": "A2"}]),
        )
        .await;
        assert_eq!(note_on_disk(dir.path(), "B").unwrap(), "see [[A2]]");
        std::fs::rename(note_path(dir.path(), "A2"), note_path(dir.path(), "A")).unwrap();

        let expected = [outcome("rename", "A", Uncertain)];
        reopened_reports(dir.path(), &saved[0], &expected).await;
    })
    .await;
}
