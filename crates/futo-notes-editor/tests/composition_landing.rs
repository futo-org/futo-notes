//! Where the caret lands when marked text ends, and what typing there does.
use futo_notes_editor::{DisplayOffset, DisplayRange, EditorSession, InlineFormat, ParagraphKey};

fn range(start: usize, end: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(start),
        end: DisplayOffset(end),
    }
}

fn composed(
    source: &str,
    marked: DisplayRange,
    text: &str,
    selection: DisplayRange,
) -> EditorSession {
    let mut session = EditorSession::open(source);
    let revision = session.revision();
    session.select(revision, marked).unwrap();
    session.compose(revision, marked, text).unwrap();
    session.select_in_composition(revision, selection).unwrap();
    session
}

fn commit(session: &mut EditorSession) {
    session
        .commit_composition(session.revision(), None, &mut |_| Ok(()))
        .unwrap();
}

fn typed(session: &mut EditorSession, text: &str) -> String {
    session
        .replace(session.revision(), session.selection(), text, &mut |_| {
            Ok(())
        })
        .unwrap();
    session.source_text()
}

#[test]
fn a_selection_across_the_marked_edge_stays_ordered_when_hidden_marks_show() {
    let mut session = composed("**abc** xyz", range(2, 5), "a\nx", range(1, 2));
    commit(&mut session);
    assert_eq!(session.display_text(), "**aba\n**xyz");
    assert_eq!(session.selection(), range(3, 4));
    assert_eq!(typed(&mut session, "Z"), "**aZa\n**xyz");
}

#[test]
fn every_landed_selection_is_ordered_and_typable() {
    let sources = ["**abc** x", "a [l](u) `c`", "- **a** b", "é *😀b*\r\nq"];
    let texts = ["", "a\nx", "**q**", "*big* box", "redfox **a**", "`"];
    let mut checked = 0;
    for source in sources {
        let length = EditorSession::open(source).display_len();
        for start in 0..=length {
            for end in start..=length {
                for text in texts {
                    let mut probe = EditorSession::open(source);
                    let revision = probe.revision();
                    if probe.compose(revision, range(start, end), text).is_err() {
                        continue;
                    }
                    let shown = length - (end - start) + text.len();
                    let opened = probe.composition().unwrap().range.start.0;
                    for from in 0..=shown {
                        for to in from..=shown {
                            let mut session = EditorSession::open(source);
                            session.compose(revision, range(start, end), text).unwrap();
                            if session
                                .select_in_composition(revision, range(from, to))
                                .is_err()
                            {
                                continue;
                            }
                            commit(&mut session);
                            let landed = session.selection();
                            let case = format!(
                                "{source:?} marked {start}..{end} as {text:?}, selected {from}..{to}, landed {landed:?}"
                            );
                            assert!(landed.start.0 <= landed.end.0, "{case}");
                            assert!(landed.end.0 <= session.display_len(), "{case}");
                            session
                                .select(session.revision(), landed)
                                .unwrap_or_else(|error| panic!("{case}: {error:?}"));
                            // Letters selected in the marked text stay selected.
                            if opened <= from && to <= opened + text.len() {
                                let selected = &text[from - opened..to - opened];
                                if selected.chars().all(char::is_alphanumeric) {
                                    let shown = session.display_text();
                                    assert_eq!(
                                        &shown[landed.start.0..landed.end.0],
                                        selected,
                                        "{case}"
                                    );
                                }
                            }
                            let mut input = EditorSession::open(source);
                            input.compose(revision, range(start, end), text).unwrap();
                            input
                                .replace(revision, range(from, to), "Q", &mut |_| Ok(()))
                                .unwrap_or_else(|error| panic!("input, {case}: {error:?}"));
                            checked += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 1_000, "{checked}");
}

#[test]
fn formatting_that_cancels_the_marked_edit_keeps_the_moved_caret() {
    let mut session = composed("abc tail", range(0, 3), "**abc**", range(3, 3));
    session
        .toggle_toolbar_format(session.revision(), InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "abc tail");
    assert_eq!(session.selection(), range(1, 1));
    assert_eq!(typed(&mut session, "X"), "aXbc tail");
}

#[test]
fn a_caret_moved_out_of_a_marked_word_stays_off_a_delimiter_row() {
    let source = "word\n| x | y |\n|---|---|\n| a | b |";
    for text in ["word", "words"] {
        let moved = 16 + text.len() - 4;
        let mut session = EditorSession::open(source);
        let revision = session.revision();
        session.select(revision, range(2, 2)).unwrap();
        session.compose(revision, range(0, 4), text).unwrap();
        session
            .select_in_composition(revision, range(moved, moved))
            .unwrap();
        commit(&mut session);
        assert_eq!(
            typed(&mut session, "Z"),
            format!("{text}\n| x | y |\n|---|---|\nZ| a | b |")
        );
    }
}

#[test]
fn a_delimiter_row_written_as_marked_text_keeps_its_caret() {
    let mut session = composed("| x | y |\n", range(10, 10), "|---|---", range(18, 18));
    commit(&mut session);
    assert_eq!(typed(&mut session, "-"), "| x | y |\n|---|----");
}

#[test]
fn deleted_formats_do_not_follow_a_caret_moved_elsewhere() {
    let mut session = composed("a **bc** xyz", range(2, 4), "", range(5, 5));
    commit(&mut session);
    assert_eq!(typed(&mut session, "X"), "a  xyXz");
}

#[test]
fn a_caret_at_the_marked_start_stays_before_an_inserted_prefix() {
    let mut session = composed("a **bc**", range(2, 4), "*x* bc", range(2, 2));
    commit(&mut session);
    assert_eq!(typed(&mut session, "Z"), "a Z*x* **bc**");
}

#[test]
fn input_past_the_marked_end_replaces_what_it_covered_when_marks_hide() {
    let mut session = EditorSession::open("ab *cd* zz");
    let revision = session.revision();
    session.compose(revision, range(0, 4), "x*bc").unwrap();
    session
        .replace(revision, range(4, 5), "D", &mut |_| Ok(()))
        .unwrap();
    assert_eq!(session.source_text(), "x*b*cD* zz");
}

#[test]
fn deleted_formats_stay_with_a_caret_reported_where_it_was() {
    let mut session = composed("**ab** cd", range(0, 2), "", range(0, 0));
    commit(&mut session);
    assert_eq!(session.active_formats(), [InlineFormat::Bold]);
}

#[test]
fn formatting_that_cancels_the_marked_edit_drops_formats_armed_elsewhere() {
    let mut session = EditorSession::open("abc tail");
    let revision = session.revision();
    session.select(revision, range(8, 8)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Italic, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(0, 3), "**abc**").unwrap();
    session
        .select_in_composition(revision, range(3, 3))
        .unwrap();
    session
        .toggle_toolbar_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    assert_eq!(typed(&mut session, "Z"), "aZbc tail");
}

#[test]
fn a_word_selected_in_partly_kept_marked_text_stays_selected() {
    let mut session = composed("*red* fox", range(0, 7), "*big* box", range(1, 4));
    commit(&mut session);
    let landed = session.selection();
    assert_eq!(&session.display_text()[landed.start.0..landed.end.0], "big");
}

#[test]
fn backspace_that_cancels_a_composition_keeps_the_caret_before_the_space() {
    let mut session = EditorSession::open("ab cd");
    session
        .replace(session.revision(), range(0, 2), "", &mut |_| Ok(()))
        .unwrap();
    let revision = session.revision();
    session.compose(revision, range(0, 0), "x").unwrap();
    session
        .select_in_composition(revision, range(1, 1))
        .unwrap();
    session
        .paragraph_key(revision, range(1, 1), ParagraphKey::Backspace, &mut |_| {
            Ok(())
        })
        .unwrap();
    assert_eq!(session.source_text(), " cd");
    assert_eq!(typed(&mut session, "Z"), "Z cd");
}

#[test]
fn input_at_a_moved_caret_stays_off_a_delimiter_row_without_a_commit_first() {
    let source = "word\n| x | y |\n|---|---|\n| a | b |";
    for text in ["word", "words"] {
        let moved = 16 + text.len() - 4;
        let mut session = EditorSession::open(source);
        let revision = session.revision();
        session.select(revision, range(2, 2)).unwrap();
        session.compose(revision, range(0, 4), text).unwrap();
        session
            .select_in_composition(revision, range(moved, moved))
            .unwrap();
        session
            .replace(revision, range(moved, moved), "Z", &mut |_| Ok(()))
            .unwrap();
        assert_eq!(
            session.source_text(),
            format!("{text}\n| x | y |\n|---|---|\nZ| a | b |")
        );
    }
}

#[test]
fn deleted_formats_do_not_follow_a_caret_fitted_back_to_the_edit() {
    let mut session = composed("| x | **y**\n|---|---|", range(6, 7), "", range(8, 8));
    commit(&mut session);
    assert!(session.active_formats().is_empty());
}

#[test]
fn a_kept_word_after_a_link_is_not_found_in_its_destination() {
    let mut session = composed("[red](fox)fox", range(0, 6), "redfox **a**", range(3, 6));
    commit(&mut session);
    assert_eq!(typed(&mut session, "Z"), "[red](fox)Z **a**");
}

#[test]
fn input_on_front_matter_is_refused_and_keeps_the_marked_text() {
    let source = "---\ntitle: x\n---\nbody";
    let mut session = EditorSession::open(source);
    let revision = session.revision();
    let all = range(0, session.display_len());
    session.compose(revision, all, "title: x\nabc").unwrap();
    session
        .select_in_composition(revision, range(2, 3))
        .unwrap();
    session
        .replace_os(revision, range(2, 3), "Z", &[], &mut |_| Ok(()))
        .unwrap_err();
    assert_eq!(session.source_text(), source);
    assert!(session.composition().is_some());
}

#[test]
fn armed_formats_end_when_a_moved_caret_is_fitted_back_to_the_edit() {
    let mut session = EditorSession::open("| x | y\n|---|---|");
    let revision = session.revision();
    session.select(revision, range(7, 7)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Italic, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(6, 7), "").unwrap();
    session
        .select_in_composition(revision, range(8, 8))
        .unwrap();
    commit(&mut session);
    assert_eq!(typed(&mut session, "Z"), "| x | Z\n|---|---|");
}

#[test]
fn composed_text_is_told_from_the_same_word_rewritten_before_it() {
    let mut session = EditorSession::open("**abc** **def**");
    let revision = session.revision();
    session.select(revision, range(7, 7)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(7, 7), "def").unwrap();
    session
        .select_in_composition(revision, range(7, 10))
        .unwrap();
    commit(&mut session);
    assert_eq!(session.selection(), range(7, 10));
}

#[test]
fn a_caret_at_the_marked_start_follows_text_the_commit_moves() {
    let mut session = composed("---", range(3, 3), "abc", range(3, 3));
    commit(&mut session);
    assert_eq!(typed(&mut session, "X"), "---\nXabc");

    let mut session = composed("**b c**", range(2, 3), "", range(2, 2));
    commit(&mut session);
    assert_eq!(session.selection(), range(2, 2));
}
