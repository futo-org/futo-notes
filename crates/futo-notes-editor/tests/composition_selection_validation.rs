use futo_notes_editor::{DisplayOffset, DisplayRange, EditorError, EditorSession, Revision};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

#[test]
fn provisional_selection_rejects_missing_composition_invalid_ranges_and_stale_revision() {
    let mut session = EditorSession::open("x tail");
    assert_eq!(
        session.select_in_composition(Revision(0), range(0, 0)),
        Err(EditorError::InvalidRange)
    );
    session.compose(Revision(0), range(0, 1), "😀abc").unwrap();
    for invalid in [range(2, 2), range(5, 4), range(13, 13)] {
        assert_eq!(
            session.select_in_composition(Revision(0), invalid),
            Err(EditorError::InvalidRange)
        );
    }
    assert!(matches!(
        session.select_in_composition(Revision(1), range(4, 4)),
        Err(EditorError::StaleRevision { .. })
    ));
    session
        .select_in_composition(Revision(0), range(6, 6))
        .unwrap();
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(6, 6));
}

#[test]
fn provisional_selection_changes_no_source_revision_history_or_opening_caret() {
    let mut session = EditorSession::open("alpha beta gamma");
    session.select(Revision(0), range(8, 8)).unwrap();
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    session
        .select_in_composition(Revision(0), range(7, 7))
        .unwrap();
    assert_eq!(session.revision(), Revision(0));
    assert_eq!(session.source_text(), "alpha beta gamma");
    session.cancel_composition(Revision(0)).unwrap();
    assert_eq!(session.selection(), range(8, 8));
    assert!(session
        .undo(Revision(0), &mut |_| panic!("no history"))
        .unwrap()
        .is_none());
}

#[test]
fn compose_clears_the_previous_provisional_selection() {
    for (selection, updated, expected) in [
        (range(3, 3), "**abcd**", range(4, 4)),
        (range(6, 6), "ab", range(2, 2)),
        (range(3, 3), "😀ab", range(6, 6)),
        (range(9, 9), "**abcd**", range(4, 4)),
    ] {
        let mut session = EditorSession::open("x tail");
        session
            .compose(Revision(0), range(0, 1), "**abc**")
            .unwrap();
        session
            .select_in_composition(Revision(0), selection)
            .unwrap();
        session.compose(Revision(0), range(0, 0), updated).unwrap();
        session
            .commit_composition(Revision(0), None, &mut |_| Ok(()))
            .unwrap();
        assert_eq!(
            session.selection(),
            expected,
            "updated {updated}, selection {selection:?}"
        );
    }
}

#[test]
fn refused_commit_retains_the_provisional_selection_for_retry() {
    let mut session = EditorSession::open("x tail");
    session
        .compose(Revision(0), range(0, 1), "**abc**")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(3, 3))
        .unwrap();
    assert!(session
        .commit_composition(Revision(0), None, &mut |_| Err("refused".into()))
        .is_err());
    assert_eq!(session.source_text(), "x tail");
    assert_eq!(session.revision(), Revision(0));
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.selection(), range(1, 1));
}

#[test]
fn unedited_front_matter_selection_uses_the_original_display() {
    let mut session = EditorSession::open("---\ntitle: x\n---\n😀");
    let display = session.display_text();
    let end = display.len();
    session
        .compose(Revision(0), range(0, end), &display)
        .unwrap();
    for offset in [end - 1, end + 1] {
        assert_eq!(
            session.select_in_composition(Revision(0), range(offset, offset)),
            Err(EditorError::InvalidRange)
        );
    }
    session
        .select_in_composition(Revision(0), range(end, end))
        .unwrap();
    session
        .commit_composition(Revision(0), None, &mut |_| panic!())
        .unwrap();
    assert_eq!(session.selection(), range(end, end));
}

#[test]
fn edited_front_matter_mark_stays_pinned_and_only_replaces_the_body() {
    let source = "---\ntitle: x\n---\nbody";
    for passive in [false, true] {
        let mut session = EditorSession::open(source);
        let opening = range(0, 13);
        if passive {
            session
                .compose(Revision(0), opening, "title: x\nbody")
                .unwrap();
        }
        let mark = session.compose(Revision(0), opening, "abc").unwrap();
        assert_eq!(mark.range, opening);
        session
            .select_in_composition(Revision(0), range(1, 1))
            .unwrap();
        session
            .commit_composition(Revision(0), None, &mut |_| Ok(()))
            .unwrap();
        assert_eq!(session.display_text(), "title: x\nabc");
        assert_eq!(session.selection(), range(10, 10));
    }
}

#[test]
fn repeated_front_matter_mark_does_not_copy_metadata_into_the_body() {
    let mut session = EditorSession::open("---\ntitle: x\n---\nbody");
    let display = session.display_text();
    session
        .compose(Revision(0), range(0, display.len()), &display)
        .unwrap();
    let change = session
        .commit_composition(Revision(0), Some(&display), &mut |_| Ok(()))
        .unwrap();
    assert!(change.is_none());
    assert_eq!(session.display_text(), display);
}

#[test]
fn oversized_provisional_utf16_offsets_are_rejected() {
    use futo_notes_editor::{DisplayUtf16Offset, DisplayUtf16Range};
    let mut session = EditorSession::open("abc");
    session.compose(Revision(0), range(0, 3), "x").unwrap();
    let offset = DisplayUtf16Offset(usize::MAX);
    assert_eq!(
        session.select_in_composition_utf16(
            Revision(0),
            DisplayUtf16Range {
                start: offset,
                end: offset,
            }
        ),
        Err(EditorError::InvalidRange)
    );
}

#[test]
fn echoed_front_matter_and_hidden_marks_map_the_body_caret_together() {
    let mut session = EditorSession::open("---\ntitle: x\n---\nbody");
    session
        .compose(Revision(0), range(0, 13), "title: x\n**abc**")
        .unwrap();
    session
        .select_in_composition(Revision(0), range(12, 12))
        .unwrap();
    session
        .commit_composition(Revision(0), None, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.display_text(), "title: x\nabc");
    assert_eq!(session.selection(), range(10, 10));
}

#[test]
fn edits_inside_echoed_metadata_while_composing_are_refused() {
    let mut session = EditorSession::open("---\ntitle: x\n---\nbody");
    session
        .compose(Revision(0), range(0, 13), "title: x\nabc")
        .unwrap();
    let result = session.replace_os(Revision(0), range(2, 3), "Z", &[], &mut |_| Ok(()));
    assert!(matches!(result, Err(EditorError::InvalidRange)));
    assert_eq!(session.display_text(), "title: x\nbody");
    assert!(session.composition().is_some());
}

#[test]
fn marked_body_formats_ignore_protected_metadata_while_drawing_and_deleting() {
    use futo_notes_editor::InlineFormat;
    for prefix in ["", "title: x\n"] {
        let mut session = EditorSession::open("---\ntitle: x\n---\n**body**");
        let mark = session
            .compose(Revision(0), range(0, 13), &format!("{prefix}bXdy"))
            .unwrap();
        for offset in prefix.len()..prefix.len() + 4 {
            assert!(mark
                .runs
                .iter()
                .any(|run| (run.start..run.end).contains(&offset)
                    && run.formats.contains(&InlineFormat::Bold)));
        }
        session
            .commit_composition(Revision(0), Some(prefix), &mut |_| Ok(()))
            .unwrap();
        assert!(session.active_formats().contains(&InlineFormat::Bold));
    }
}
