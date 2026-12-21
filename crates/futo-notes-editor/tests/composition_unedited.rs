use futo_notes_editor::{
    Affinity, DisplayOffset, DisplayRange, EditorSession, InlineFormat, Revision,
};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

fn assert_unedited_finish(session: &mut EditorSession, source: &str, caret: usize) {
    let mut accepted = 0;
    let change = session
        .commit_composition(Revision(0), None, &mut |_| {
            accepted += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(session.source_text(), source);
    assert!(change.is_none());
    assert_eq!(accepted, 0);
    assert_eq!(session.revision(), Revision(0));
    assert_eq!(session.selection(), range(caret, caret));
    assert!(session.composition().is_none());
    assert!(session
        .undo(Revision(0), &mut |_| panic!("no history step"))
        .unwrap()
        .is_none());
}

#[test]
fn unedited_composition_at_a_crlf_endpoint_writes_nothing() {
    let source = "a\r\nb";
    let mut session = EditorSession::open(source);
    session.select(Revision(0), range(1, 1)).unwrap();
    session.compose(Revision(0), range(0, 2), "a\r").unwrap();
    assert_unedited_finish(&mut session, source, 1);
}

#[test]
fn unedited_composition_keeps_carried_bold_armed_for_next_input() {
    let source = "alpha beta gamma";
    let mut session = EditorSession::open(source);
    session
        .select_with_affinity(Revision(0), range(10, 10), Affinity::Forward)
        .unwrap();
    assert!(session
        .toggle_format(Revision(0), InlineFormat::Bold, &mut |_| panic!(
            "no format edit"
        ))
        .unwrap()
        .is_none());
    session.compose(Revision(0), range(6, 10), "beta").unwrap();
    assert_unedited_finish(&mut session, source, 10);
    assert_eq!(session.affinity(), Affinity::Forward);
    assert_eq!(session.active_formats(), [InlineFormat::Bold]);
    session
        .replace(Revision(0), range(10, 10), "X", &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "alpha beta**X** gamma");
}

#[test]
fn unedited_composition_covering_front_matter_and_body_writes_nothing() {
    let source = "---\ntitle: x\n---\nbody";
    let mut session = EditorSession::open(source);
    session.select(Revision(0), range(11, 11)).unwrap();
    assert_eq!(session.display_text(), "title: x\nbody");
    session
        .compose(Revision(0), range(0, 13), "title: x\nbody")
        .unwrap();
    assert_unedited_finish(&mut session, source, 11);
}
