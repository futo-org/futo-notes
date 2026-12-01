//! Marks a paste or Enter closes at a line break and opens again on the
//! text after it: where they open, and which block that text belongs to.
use super::{paste, range, DisplayOffset, EditorSession, ParagraphKey, Revision};

#[test]
fn emphasis_opened_again_after_a_pasted_line_break_starts_at_the_text() {
    // Bold opened again before a space would not read as bold, so a line
    // the tail starts begins at its text. Inside a link label or code span
    // the paste writes what main writes, and marks that would read as a
    // block stay as written.
    for (source, at, text, expected, display) in [
        // The text after the caret keeps a line of its own after a block.
        (
            "start **bold words** end",
            10,
            "it\n# x",
            "start **boldit**\n# x\n**words** end",
            "start boldit\nx\nwords end",
        ),
        (
            "**bold words**",
            4,
            "x\n- y",
            "**boldx**\n- y\n**words**",
            "boldx\n\u{fffc}y\nwords",
        ),
        // `~~~phrase` would open a fence: the strike stays as written.
        (
            "~~a ~phrase~~",
            1,
            "x\n# h",
            "~~ax~~\n# h\n~~ ~phrase~~",
            "ax\nh\n~~ ~phrase~~",
        ),
        // The text after the caret joins a pasted line holding no text, or
        // one that starts with a space of its own.
        (
            "**bold words**",
            4,
            "x\n\n",
            "**boldx**\n**words**",
            "boldx\nwords",
        ),
        (
            "**bold words**",
            4,
            "x\n y",
            "**boldx**\n **y words**",
            "boldx\ny words",
        ),
        ("`ab cd`", 2, "x\n\n", "`abx`\n` cd`", "abx\n cd"),
        ("[a b](u)", 1, "x\n\n", "[ax](u)\n[ b](u)", "ax\n b"),
        // Bold inside a link label: the label keeps its space.
        (
            "[**ab cd**](u)",
            2,
            "x\n- y",
            "[**abx**](u)\n- y\n[** cd**](u)",
            "abx\n\u{fffc}y\n** cd**",
        ),
        (
            "[**ab cd**](u)",
            2,
            "x\n\n",
            "[**abx**](u)\n[** cd**](u)",
            "abx\n** cd**",
        ),
        // A bare pasted quote marker gains the space the quote needs.
        (
            "> [abcd](u)",
            2,
            "x\n> ",
            "> [abx](u)\n> [ cd](u)",
            "abx\n cd",
        ),
        ("> `abcd`", 2, "x\n> ", "> `abx`\n> ` cd`", "abx\n cd"),
        (
            "> [**abcd**](u)",
            2,
            "x\n> ",
            "> [**abx**](u)\n> [** cd**](u)",
            "abx\n** cd**",
        ),
        ("> **abcd**", 2, "x\n> ", "> **abx**\n> **cd**", "abx\ncd"),
        // A bare `>` with no space is no quote marker on main's line, so the
        // tail does not become a quote line either: main's spelling.
        (
            "> **abcd**",
            2,
            "x\n>",
            "> **abx**\n>** cd**",
            "abx\n>** cd**",
        ),
        ("> *ab cd*", 2, "x\n>", "> *abx*\n>* cd*", "abx\n>* cd*"),
        (">> *ab cd*", 2, "x\n>>", ">> *abx*\n>>* cd*", "abx\n>* cd*"),
        // Moved marks would merge with the marks after them: main's spelling.
        (
            "**a **b**c**",
            1,
            "x\n# h",
            "**ax**\n# h\n** **b**c**",
            "ax\nh\n** bc**",
        ),
    ] {
        let s = paste(source, range(at, at), text, None);
        assert_eq!(s.source_text(), expected, "{source:?} + {text:?}");
        assert_eq!(s.display_text(), display, "{source:?} + {text:?}");
    }
}

#[test]
fn a_tail_after_a_pasted_list_item_is_not_part_of_the_item() {
    // clipboard.md: the text after the caret keeps a line of its own, so
    // lifting the pasted item does not carry it along.
    let s = paste("**bold words**", range(4, 4), "x\n- y", None);
    let display = s.display_text();
    let item = display.find('y').unwrap();
    let lifted = s
        .block_at(s.revision(), DisplayOffset(item))
        .unwrap()
        .unwrap();
    assert!(
        lifted.range.end.0 <= display.find("words").unwrap(),
        "{lifted:?} in {display:?}"
    );
}

/// Enter after `needle`'s first display occurrence.
fn enter_after(source: &str, needle: &str) -> EditorSession {
    let mut s = EditorSession::open(source);
    let at = s.display_text().find(needle).unwrap() + needle.len();
    s.select(Revision(0), range(at, at)).unwrap();
    s.paragraph_key(
        s.revision(),
        range(at, at),
        ParagraphKey::Enter,
        &mut |_| Ok(()),
    )
    .unwrap();
    s
}

#[test]
fn enter_inside_emphasis_starts_the_new_line_at_the_text() {
    for (source, needle, expected) in [
        ("**bold words**", "bold", "**bold**\n**words**"),
        ("- *ab cd*", "ab", "- *ab*\n- *cd*"),
        ("> **bold words**", "bold", "> **bold**\n> **words**"),
        (
            "- prev\n- item\n **ab cd**",
            "ab",
            "- prev\n- item\n **ab**\n**cd**",
        ),
        // Main escapes a tail that would read as a bullet; at the text it
        // stays italic.
        ("*a b*", "a", "*a*\n*b*"),
        ("> *ab cd*", "ab", "> *ab*\n> *cd*"),
        // Moved marks would merge with the marks after them: main's spelling.
        ("**a **b**c**", "a", "**a**\n** **b**c**"),
        // Unformatted text keeps its space, as typed.
        ("- a b", "a", "- a\n-  b"),
    ] {
        assert_eq!(
            enter_after(source, needle).source_text(),
            expected,
            "{source:?}"
        );
    }
}

#[test]
fn enter_inside_emphasis_leaves_the_new_line_out_of_the_item_above() {
    // An indented line under `- item` split inside bold: the second half
    // starts at its text, so lifting the item does not carry it along.
    let s = enter_after("- prev\n- item\n **ab cd**", "ab");
    let display = s.display_text();
    let item = display.find("item").unwrap();
    let lifted = s
        .block_at(s.revision(), DisplayOffset(item))
        .unwrap()
        .unwrap();
    assert!(
        lifted.range.end.0 <= display.rfind("cd").unwrap(),
        "{lifted:?} in {display:?}"
    );
}
