use futo_notes_editor::{DisplayOffset, DisplayRange, EditorSession, InlineFormat, Revision};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

#[test]
fn provisional_caret_commits_through_hidden_marks_and_redo_keeps_it() {
    let mut session = EditorSession::open("x tail");
    session
        .compose(Revision(0), range(0, 1), "**abc**")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(3, 3))
        .unwrap();
    let change = session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap()
        .unwrap();
    assert_eq!(change.selection, range(1, 1));
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    session.redo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.selection(), range(1, 1));
    session
        .replace(
            session.revision(),
            session.selection(),
            "X",
            &mut |_| Ok(()),
        )
        .unwrap();
    assert_eq!(session.display_text(), "aXbc tail");
}

#[test]
fn provisional_selection_maps_marks_before_the_open_range() {
    let mut session = EditorSession::open("x *b ");
    session
        .compose(Revision(0), range(5, 5), "b https://x.test/a* ")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(3, 4))
        .unwrap();
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(2, 3));
    session
        .replace(
            session.revision(),
            session.selection(),
            "B",
            &mut |_| Ok(()),
        )
        .unwrap();
    assert_eq!(session.source_text(), "x *B b https://x.test/a* ");
}

#[test]
fn command_commits_at_the_provisional_caret() {
    let mut session = EditorSession::open("x tail");
    session
        .compose(Revision(0), range(0, 1), "**abc**")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(3, 3))
        .unwrap();
    session
        .toggle_format(Revision(0), InlineFormat::Italic, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(1, 1));
    assert!(session.composition().is_none());
    session
        .replace(
            session.revision(),
            session.selection(),
            "X",
            &mut |_| Ok(()),
        )
        .unwrap();
    assert_eq!(session.display_text(), "aXbc tail");
}

#[test]
fn input_commits_the_stored_caret_and_addresses_provisional_coordinates() {
    let mut session = EditorSession::open("x tail");
    session
        .compose(Revision(0), range(0, 1), "**abc**")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(3, 3))
        .unwrap();
    session
        .replace(Revision(0), range(3, 3), "X", &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.display_text(), "aXbc tail");
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.display_text(), "abc tail");
    assert_eq!(session.selection(), range(1, 1));
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.source_text(), "x tail");
}

#[test]
fn unedited_mark_lands_the_provisional_selection_without_writing() {
    for implicit in [false, true] {
        let mut session = EditorSession::open("alpha beta gamma");
        session.select(Revision(0), range(8, 8)).unwrap();
        session.compose(Revision(0), range(6, 10), "beta").unwrap();
        session
            .select_in_composition(Revision(0), range(7, 9))
            .unwrap();
        if implicit {
            session
                .toggle_format(Revision(0), InlineFormat::Bold, &mut |_| Ok(()))
                .unwrap();
            assert_eq!(session.source_text(), "alpha b**et**a gamma");
            session.undo(session.revision(), &mut |_| Ok(())).unwrap();
        } else {
            assert!(session
                .commit_composition(Revision(0), None, &mut |_| panic!("no write"))
                .unwrap()
                .is_none());
        }
        assert_eq!(session.selection(), range(7, 9));
        assert!(session
            .undo(session.revision(), &mut |_| panic!(
                "no composition history"
            ))
            .unwrap()
            .is_none());
    }
}

#[test]
fn compose_update_implies_its_own_end_caret_when_the_host_skips_an_echo() {
    let mut session = EditorSession::open("");
    session.compose(Revision(0), range(0, 0), "ab").unwrap();
    session
        .select_in_composition(Revision(0), range(1, 1))
        .unwrap();
    session.compose(Revision(0), range(0, 0), "abc").unwrap();
    // Android's mirror already has caret 3, so its echo shortcut sends no selection.
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(3, 3));
    session
        .replace(
            session.revision(),
            session.selection(),
            "X",
            &mut |_| Ok(()),
        )
        .unwrap();
    assert_eq!(session.display_text(), "abcX");
}

#[test]
fn flattened_cell_composition_maps_the_caret_before_the_next_character() {
    assert_flattened_cell_caret("a\r\nb", "a Xb");
}

#[test]
fn flattened_cell_composition_keeps_the_caret_on_an_emoji_boundary() {
    assert_flattened_cell_caret("a\r\n😀z", "a X😀z");
}

fn assert_flattened_cell_caret(marked: &str, expected: &str) {
    for implicit in [false, true] {
        let mut session = EditorSession::open("| x | y |\n|---|---|");
        let start = session.display_text().find('x').unwrap();
        session
            .select(Revision(0), range(start, start + 1))
            .unwrap();
        session
            .compose(Revision(0), range(start, start + 1), marked)
            .unwrap();
        session
            .select_in_composition(Revision(0), range(start + 3, start + 3))
            .unwrap();
        if implicit {
            session
                .replace(Revision(0), range(start + 3, start + 3), "X", &mut |_| {
                    Ok(())
                })
                .unwrap();
        } else {
            session
                .commit_composition(Revision(0), None, &mut |_| Ok(()))
                .unwrap();
            assert_eq!(session.selection(), range(start + 2, start + 2));
            assert!(session
                .display_text()
                .is_char_boundary(session.selection().start.0));
            session
                .replace(
                    session.revision(),
                    session.selection(),
                    "X",
                    &mut |_| Ok(()),
                )
                .unwrap();
        }
        assert!(
            session.display_text().contains(expected),
            "implicit: {implicit}"
        );
    }
}

#[test]
fn formatting_a_marked_selection_is_one_acceptance_and_two_undo_steps() {
    let mut session = EditorSession::open("");
    session.compose(Revision(0), range(0, 0), "abc").unwrap();
    session
        .select_in_composition(Revision(0), range(0, 3))
        .unwrap();
    let mut calls = 0;
    let change = session
        .toggle_format(Revision(0), InlineFormat::Bold, &mut |_| {
            calls += 1;
            Ok(())
        })
        .unwrap()
        .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(change.previous_revision, Revision(0));
    assert_eq!(change.inserted, "abc");
    assert_eq!(session.source_text(), "**abc**");
    for source in ["abc", ""] {
        session.undo(session.revision(), &mut |_| Ok(())).unwrap();
        assert_eq!(session.source_text(), source);
    }
}

#[test]
fn refusing_formatting_keeps_the_marked_selection_pending() {
    let mut session = EditorSession::open("");
    session.compose(Revision(0), range(0, 0), "abc").unwrap();
    session
        .select_in_composition(Revision(0), range(1, 2))
        .unwrap();
    assert!(session
        .toggle_format(Revision(0), InlineFormat::Bold, &mut |_| {
            Err("refuse formatted word".into())
        })
        .is_err());
    assert_eq!(session.source_text(), "");
    assert_eq!(session.revision(), Revision(0));
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(1, 2));
}
