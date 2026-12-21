use futo_notes_editor::{Affinity, DisplayOffset, DisplayRange, EditorSession, Revision};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

#[test]
fn unedited_marked_word_keeps_its_caret_and_affinity_before_typing() {
    for (caret, written) in [
        (6, "alpha Xbeta gamma"),
        (8, "alpha beXta gamma"),
        (10, "alpha betaX gamma"),
    ] {
        for affinity in [Affinity::Forward, Affinity::Backward] {
            let mut session = EditorSession::open("alpha beta gamma");
            session
                .select_with_affinity(Revision(0), range(caret, caret), affinity)
                .unwrap();
            session.compose(Revision(0), range(6, 10), "beta").unwrap();
            assert!(session
                .commit_composition(Revision(0), None, &mut |_| panic!("no source edit"))
                .unwrap()
                .is_none());
            assert_eq!(session.selection(), range(caret, caret));
            assert_eq!(session.affinity(), affinity);
            assert_eq!(session.revision(), Revision(0));
            assert!(session.composition().is_none());
            assert!(session
                .undo(Revision(0), &mut |_| panic!("no history"))
                .unwrap()
                .is_none());
            session
                .replace(Revision(0), session.selection(), "X", &mut |_| Ok(()))
                .unwrap();
            assert_eq!(session.source_text(), written);
        }
    }
}

#[test]
fn repeated_compose_calls_finish_at_marked_end_even_when_text_returns_unchanged() {
    for opening_text in ["beta", "bet"] {
        let mut session = EditorSession::open("alpha beta gamma");
        session.select(Revision(0), range(8, 8)).unwrap();
        session
            .compose(Revision(0), range(6, 10), opening_text)
            .unwrap();
        session.compose(Revision(0), range(6, 10), "beta").unwrap();
        assert!(session
            .commit_composition(Revision(0), None, &mut |_| panic!("no source edit"))
            .unwrap()
            .is_none());
        assert_eq!(session.selection(), range(10, 10));
    }
}

#[test]
fn host_supplied_commit_text_finishes_at_marked_end_even_when_unchanged() {
    let mut session = EditorSession::open("alpha beta gamma");
    session.select(Revision(0), range(8, 8)).unwrap();
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    assert!(session
        .commit_composition(Revision(0), Some("beta"), &mut |_| panic!("no source edit"))
        .unwrap()
        .is_none());
    assert_eq!(session.selection(), range(10, 10));
}

#[test]
fn unedited_marked_word_moves_a_caret_outside_its_range_to_marked_end() {
    for caret in [5, 11] {
        let mut session = EditorSession::open("alpha beta gamma");
        session.select(Revision(0), range(caret, caret)).unwrap();
        session.compose(Revision(0), range(6, 10), "beta").unwrap();
        assert!(session
            .commit_composition(Revision(0), None, &mut |_| panic!("no source edit"))
            .unwrap()
            .is_none());
        assert_eq!(session.selection(), range(10, 10));
    }
}
