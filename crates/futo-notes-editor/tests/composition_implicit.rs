use futo_notes_editor::{
    Affinity, DisplayOffset, DisplayRange, EditorSession, InlineFormat, Revision,
};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

#[test]
fn toolbar_during_unedited_composition_formats_the_original_carets_word() {
    for explicit in [true, false] {
        let mut session = EditorSession::open("alpha beta gamma");
        session.select(Revision(0), range(8, 8)).unwrap();
        session.compose(Revision(0), range(6, 10), "beta").unwrap();
        if explicit {
            session
                .commit_composition(Revision(0), None, &mut |_| panic!("no composition edit"))
                .unwrap();
        }
        session
            .toggle_toolbar_format(Revision(0), InlineFormat::Bold, &mut |_| Ok(()))
            .unwrap();
        assert_eq!(
            session.source_text(),
            "alpha **beta** gamma",
            "explicit: {explicit}"
        );
        assert_eq!(session.selection(), range(8, 8));
        assert!(session.composition().is_none());
        session
            .undo(session.revision(), &mut |_| Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(session.source_text(), "alpha beta gamma");
        assert!(session
            .undo(session.revision(), &mut |_| panic!(
                "no composition history"
            ))
            .unwrap()
            .is_none());
    }
}

#[test]
fn input_during_unedited_composition_keeps_the_original_carets_source_side() {
    for explicit in [true, false] {
        let mut session = EditorSession::open("be**ta**");
        session
            .select_with_affinity(Revision(0), range(2, 2), Affinity::Forward)
            .unwrap();
        session.compose(Revision(0), range(0, 4), "beta").unwrap();
        if explicit {
            session
                .commit_composition(Revision(0), None, &mut |_| panic!("no composition edit"))
                .unwrap();
        }
        session
            .replace(Revision(0), range(2, 2), "X", &mut |_| Ok(()))
            .unwrap();
        assert_eq!(session.source_text(), "be**Xta**", "explicit: {explicit}");
        assert_eq!(session.selection(), range(3, 3));
        assert!(session.composition().is_none());
        session
            .undo(session.revision(), &mut |_| Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(session.source_text(), "be**ta**");
        assert_eq!(session.selection(), range(2, 2));
        assert_eq!(session.affinity(), Affinity::Forward);
        assert!(session
            .undo(session.revision(), &mut |_| panic!(
                "no composition history"
            ))
            .unwrap()
            .is_none());
    }
}

#[test]
fn input_after_an_unchanged_composition_undoes_to_the_landed_caret() {
    let mut session = EditorSession::open("alpha beta gamma");
    session.select(Revision(0), range(8, 8)).unwrap();
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    session
        .select_in_composition(Revision(0), range(7, 7))
        .unwrap();
    session
        .replace(Revision(0), range(7, 7), "X", &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "alpha bXeta gamma");
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.source_text(), "alpha beta gamma");
    assert_eq!(session.selection(), range(7, 7));
}

#[test]
fn toolbar_after_an_unchanged_composition_undoes_to_the_landed_caret() {
    let mut session = EditorSession::open("alpha beta gamma");
    session.select(Revision(0), range(8, 8)).unwrap();
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    session
        .select_in_composition(Revision(0), range(7, 7))
        .unwrap();
    session
        .toggle_toolbar_format(Revision(0), InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "alpha **beta** gamma");
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.source_text(), "alpha beta gamma");
    assert_eq!(session.selection(), range(7, 7));
}

#[test]
fn toolbar_dispatch_reads_the_range_landed_by_composition() {
    let mut session = EditorSession::open("alpha beta gamma");
    session.select(Revision(0), range(8, 8)).unwrap();
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    session
        .select_in_composition(Revision(0), range(7, 9))
        .unwrap();
    session
        .toggle_toolbar_format(Revision(0), InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "alpha b**et**a gamma");
    session.undo(session.revision(), &mut |_| Ok(())).unwrap();
    assert_eq!(session.selection(), range(7, 9));
}
