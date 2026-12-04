use super::*;

/// `lines` of text, each on its own baseline on page 0 (a line starting with `\f` on the
/// next page), at 10pt per character, 20pt apart; a `|` is a gap as wide as one character
/// (a table's next cell), drawn as nothing.
fn printed(lines: &[&str]) -> Vec<Glyph> {
    let mut glyphs = Vec::new();
    let mut page = 0;
    for (row, line) in lines.iter().enumerate() {
        let line = match line.strip_prefix('\u{c}') {
            Some(rest) => {
                page += 1;
                rest
            }
            None => line,
        };
        let y = 700.0 - 20.0 * row as f32;
        for (column, character) in line.chars().enumerate() {
            if character == '|' {
                continue;
            }
            let x = 10.0 * column as f32;
            glyphs.push(Glyph {
                page,
                text: character.to_string(),
                rect: Rect {
                    x0: x,
                    y0: y - 3.0,
                    x1: x + 10.0,
                    y1: y + 12.0,
                },
                origin: (x, y),
            });
        }
    }
    glyphs
}

/// The link written `before[text]after`.
fn link(written: &str) -> PrintedLink {
    let (before, rest) = written.split_once('[').unwrap();
    let (text, after) = rest.split_once(']').unwrap();
    PrintedLink {
        text: text.to_string(),
        url: format!("https://example.com/{text}"),
        before: before.to_string(),
        after: after.to_string(),
    }
}

/// Each link's rects as `page:x0-x1@y0` strings.
fn found(lines: &[&str], links: &[&str]) -> Vec<Option<Vec<String>>> {
    let links: Vec<PrintedLink> = links.iter().map(|written| link(written)).collect();
    find(&printed(lines), &links)
        .into_iter()
        .map(|rects| {
            rects.map(|rects| {
                rects
                    .into_iter()
                    .map(|(page, rect)| format!("{page}:{}-{}@{}", rect.x0, rect.x1, rect.y0))
                    .collect()
            })
        })
        .collect()
}

#[test]
fn a_repeated_text_resolves_by_order() {
    assert_eq!(
        found(&["docs then docs"], &["\n[docs] then", "then [docs]\n"]),
        [
            Some(vec!["0:0-40@697".into()]),
            Some(vec!["0:100-140@697".into()])
        ]
    );
}

#[test]
fn the_same_words_printed_unlinked_before_a_link_are_passed_over() {
    assert_eq!(
        found(
            &["see the docs, then docs here"],
            &["the docs, then [docs] here\n"]
        ),
        [Some(vec!["0:190-230@697".into()])]
    );
}

#[test]
fn a_link_never_matches_inside_a_word() {
    assert_eq!(
        found(&["A cat sat; a link"], &["\nA cat sat; [a] link\n"]),
        [Some(vec!["0:110-120@697".into()])]
    );
}

#[test]
fn a_link_inside_a_word_matches_where_its_letters_stand() {
    assert_eq!(
        found(&["bar then foobar"], &["then foo[bar]\n"]),
        [Some(vec!["0:120-150@697".into()])]
    );
}

#[test]
fn a_link_wrapped_over_lines_and_pages_gets_a_rect_per_line() {
    assert_eq!(
        found(
            &["see the long", "link text", "\u{c}goes on here"],
            &["\nsee [the long link text goes on] here\n"]
        ),
        [Some(vec![
            "0:40-120@697".into(),
            "0:0-90@677".into(),
            "1:0-70@657".into()
        ])]
    );
}

#[test]
fn an_address_wrapped_mid_word_still_matches() {
    assert_eq!(
        found(
            &["at https://futo.", "org/notes now"],
            &["\nat [https://futo.org/notes] now\n"]
        ),
        [Some(vec!["0:30-160@697".into(), "0:0-90@677".into()])]
    );
}

#[test]
fn a_space_in_the_text_is_not_skipped_and_a_missing_one_is_not_invented() {
    assert_eq!(found(&["bonesare cool"], &["\n[bones are cool]\n"]), [None]);
    assert_eq!(found(&["foo bar"], &["\n[foobar]\n"]), [None]);
}

#[test]
fn an_unmatched_link_leaves_the_search_where_it_was() {
    assert_eq!(
        found(&["one two"], &["[missing]", "one [two]\n"]),
        [None, Some(vec!["0:40-70@697".into()])]
    );
}

#[test]
fn a_link_in_a_table_cell_is_found_beside_the_next_cell() {
    // A cell's edges are whitespace in its context (`printedLinks.ts`): the next cell is
    // printed on the same line, past a gap.
    assert_eq!(
        found(&["name|site|end"], &[" [site] "]),
        [Some(vec!["0:50-90@697".into()])]
    );
}

#[test]
fn a_standalone_link_line_never_links_the_same_word_in_a_sentence() {
    // `Read the docs here.` then a line holding only `[docs](…)`.
    assert_eq!(
        found(&["Read the docs here.", "docs"], &["\n[docs]\n"]),
        [Some(vec!["0:0-40@677".into()])]
    );
    // Nor the word at a sentence's start or end, the other edge being mid-line.
    assert_eq!(
        found(&["docs here", "the docs", "docs"], &["\n[docs]\n"]),
        [Some(vec!["0:0-40@657".into()])]
    );
}

#[test]
fn a_line_edge_is_not_a_table_cells_edge() {
    assert_eq!(found(&["name|site|end"], &["\n[site]\n"]), [None]);
}

#[test]
fn identical_lines_that_cannot_be_told_apart_are_left_unlinked() {
    // One of two printed `docs` lines is the link, and nothing tells which.
    assert_eq!(found(&["docs", "docs"], &["\n[docs]\n"]), [None]);
    assert_eq!(
        found(&["docs", "x", "docs"], &["\n[docs]\n", "\n[x]\n"]),
        [None, Some(vec!["0:0-10@677".into()])]
    );
    // Both are links: each takes its own line, in order.
    assert_eq!(
        found(&["docs", "docs"], &["\n[docs]\n", "\n[docs]\n"]),
        [
            Some(vec!["0:0-40@697".into()]),
            Some(vec!["0:0-40@677".into()])
        ]
    );
}

#[test]
fn a_link_found_before_the_previous_one_is_left_unlinked() {
    assert_eq!(
        found(&["beta", "alpha"], &["\n[alpha]\n", "\n[beta]\n"]),
        [Some(vec!["0:0-50@677".into()]), None]
    );
}

#[test]
fn whitespace_beside_a_line_edge_is_taken_in_by_it() {
    assert_eq!(
        found(&["  go  ", "go on"], &["\n  [go ]  \n"]),
        [Some(vec!["0:20-40@697".into()])]
    );
}

#[test]
fn a_space_skia_leaves_undrawn_after_an_emoji_is_still_a_space() {
    // As WebKitGTK printed `Emoji 🎉 [party](…)`: the emoji's box ends 2.2pt before the
    // `p`, the space between them never drawn; a kerned pair is 0.1pt apart at most.
    let glyph = |text: &str, x0: f32, x1: f32| Glyph {
        page: 0,
        text: text.to_string(),
        rect: Rect {
            x0,
            y0: 465.6,
            x1,
            y1: 478.5,
        },
        origin: (x0, 468.4),
    };
    let glyphs = [
        glyph("🎉", 86.9, 102.9),
        glyph("p", 105.1, 113.6),
        glyph("f", 113.6, 117.0),
        glyph("t", 117.1, 121.9),
    ];
    let links = [link("🎉 [pft]\n")];
    let found = find(&glyphs, &links);
    assert_eq!(found[0].as_ref().map(|rects| rects[0].1.x0), Some(105.1));
}

#[test]
fn whitespace_in_the_link_text_is_normalized() {
    assert_eq!(
        found(&["a b  c"], &["a [  b\n c ]\n"]),
        [Some(vec!["0:20-60@697".into()])]
    );
}
