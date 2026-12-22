//! Marked text that ends keeps the caret by what the display shows.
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
fn a_letter_after_marked_text_stays_selected_when_its_marks_are_respelled() {
    let mut session = EditorSession::open("a _b_");
    let revision = session.revision();
    session.select(revision, range(2, 2)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(2, 2), "x").unwrap();
    session
        .select_in_composition(revision, range(3, 4))
        .unwrap();
    commit(&mut session);
    assert_eq!(session.display_text(), "a xb");
    assert_eq!(session.selection(), range(3, 4));
}

#[test]
fn a_composed_asterisk_is_told_from_hidden_marks() {
    let mut session = EditorSession::open("**abc**");
    let revision = session.revision();
    session.select(revision, range(3, 3)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(2, 3), "*").unwrap();
    session
        .select_in_composition(revision, range(3, 3))
        .unwrap();
    commit(&mut session);
    assert_eq!(session.display_text(), "ab*");
    assert_eq!(session.selection(), range(3, 3));
}

/// A commit that leaves the display as it showed leaves the selection too.
#[test]
fn a_selection_stays_where_it_showed_when_the_commit_shows_the_same_text() {
    let sources = [
        "a _b_",
        "_a_ b",
        "**abc**",
        "*a*b _c_",
        "a ~~b~~ c",
        "é **😀b** q",
    ];
    let mut checked = 0;
    for source in sources {
        let length = EditorSession::open(source).display_len();
        for (start, end) in (0..=length).flat_map(|a| (a..=length).map(move |b| (a, b))) {
            for text in ["", "x", "*", "_", "b c", "**", "é"] {
                for format in [
                    None,
                    Some(InlineFormat::Bold),
                    Some(InlineFormat::Italic),
                    Some(InlineFormat::Strike),
                    Some(InlineFormat::Code),
                ] {
                    let open = || {
                        let mut session = EditorSession::open(source);
                        let revision = session.revision();
                        let caret = if format.is_some() { end } else { start };
                        session.select(revision, range(caret, end)).ok()?;
                        if let Some(format) = format {
                            session
                                .toggle_format(revision, format, &mut |_| Ok(()))
                                .ok()?;
                        }
                        let revision = session.revision();
                        session.compose(revision, range(start, end), text).ok()?;
                        Some(session)
                    };
                    let Some(probe) = open() else { continue };
                    let was = probe.display_text();
                    if was.len() != length {
                        continue;
                    }
                    let shown = format!("{}{text}{}", &was[..start], &was[end..]);
                    for from in 0..=shown.len() {
                        for to in from..=shown.len() {
                            let mut session = open().unwrap();
                            let revision = session.revision();
                            let selected = range(from, to);
                            if session.select_in_composition(revision, selected).is_err() {
                                continue;
                            }
                            commit(&mut session);
                            if session.display_text() != shown {
                                continue;
                            }
                            checked += 1;
                            assert_eq!(
                                session.selection(),
                                selected,
                                "{source:?} {start}..{end} {format:?} {text:?} -> {:?}",
                                session.source_text()
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}

#[test]
fn backspace_that_cancels_a_composition_keeps_the_code_block_selected() {
    let source = "```\nabc\n```";
    let mut session = EditorSession::open(source);
    let revision = session.revision();
    session
        .select_code_block(revision, DisplayOffset(1))
        .unwrap();
    let block = session.selection();
    let text = format!("{source}\n");
    session.compose(revision, block, &text).unwrap();
    let result = session.paragraph_key(revision, range(4, 4), ParagraphKey::Backspace, &mut |_| {
        Ok(())
    });
    assert!(result.is_ok());
    assert_eq!(session.source_text(), source);
    assert!(session.selected_block().is_some());
}

#[test]
fn a_selection_ending_where_marked_text_opens_leaves_out_the_marks_it_shows() {
    let mut session = composed("a**b**c", range(1, 3), " Xc", range(0, 1));
    let input = session.replace(session.revision(), range(0, 1), "Z", &mut |_| Ok(()));
    assert!(input.is_ok());
    assert_eq!(session.source_text(), "Z** X**c");
    let mut session = composed("a**b**c", range(1, 3), " Xc", range(0, 1));
    commit(&mut session);
    assert_eq!(session.selection(), range(0, 1));
}

#[test]
fn a_selection_ending_where_marked_text_opens_in_a_cell_leaves_that_text_out() {
    let mut session = EditorSession::open("| **a** | b |\n|---|---|\n| c | d |");
    let revision = session.revision();
    session.select(revision, range(4, 4)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(4, 4), "a\nx").unwrap();
    session
        .select_in_composition(revision, range(2, 4))
        .unwrap();
    commit(&mut session);
    assert_eq!(session.selection(), range(2, 4));
}

#[test]
fn an_edit_that_changes_the_lines_below_keeps_a_selection_there_on_its_character() {
    let mut session = composed("~~\n~~~~foo\né\n~~~", range(2, 2), "~", range(9, 9));
    commit(&mut session);
    assert!(session
        .display_text()
        .is_char_boundary(session.selection().start.0));
    typed(&mut session, "Q");
}

#[test]
fn a_letter_after_text_flattened_into_a_cell_stays_selected() {
    let source = "| a _b_ | z |\n|---|---|";
    let mut session = EditorSession::open(source);
    let revision = session.revision();
    session.select(revision, range(4, 4)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Bold, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(4, 4), "x\ny").unwrap();
    session
        .replace(revision, range(7, 8), "Z", &mut |_| Ok(()))
        .unwrap();
    assert!(session.display_text().starts_with("| a x yZ | z |"));
}

#[test]
fn a_letter_after_marked_text_that_loses_a_space_stays_selected() {
    let mut session = EditorSession::open("<\n    _f_ g");
    let revision = session.revision();
    session.select(revision, range(2, 2)).unwrap();
    session
        .toggle_format(revision, InlineFormat::Italic, &mut |_| Ok(()))
        .unwrap();
    session.compose(revision, range(2, 2), " X").unwrap();
    session
        .select_in_composition(revision, range(4, 5))
        .unwrap();
    commit(&mut session);
    let landed = session.selection();
    assert_eq!(&session.display_text()[landed.start.0..landed.end.0], "f");
}

#[test]
fn a_caret_in_a_deleted_word_stays_after_the_indent_it_leaves_showing() {
    let mut session = composed("    abc", range(0, 3), "", range(0, 0));
    commit(&mut session);
    assert_eq!(typed(&mut session, "Q"), "    Q");
}

#[test]
fn a_caret_at_the_marked_end_lands_as_an_unreported_one_does() {
    let mut session = composed(" \n```\n _<", range(0, 2), "t\n", range(2, 2));
    commit(&mut session);
    let reported = session.selection();
    let mut session = EditorSession::open(" \n```\n _<");
    let revision = session.revision();
    session.select(revision, range(0, 2)).unwrap();
    session.compose(revision, range(0, 2), "t\n").unwrap();
    commit(&mut session);
    assert_eq!(reported, session.selection());
}
