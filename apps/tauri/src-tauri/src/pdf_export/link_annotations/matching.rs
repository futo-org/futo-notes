//! Where each printed link's text is among the PDF's glyphs. The links come in document order
//! and the glyphs in drawing order (page by page, line by line), so each link is searched for
//! from just past the previous one found. A match must also have the link's printed context
//! beside it (`PrintedLink::before`, `after`): the same words printed unlinked between two
//! links (`the docs, then [docs](…)`), or inside a word (`a` in `cat`), are passed over.
//!
//! Whitespace and line breaks are normalized: whitespace in the page's text matches any run of
//! space glyphs, wide gaps and line breaks, and a line break alone may fall between two
//! characters the page has together (a long address wrapped mid-word).

use super::glyphs::{Glyph, Rect};
use crate::pdf_export::PrintedLink;

/// One step of the glyph stream.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    /// A character, drawn by the glyph at that index.
    Char(char, usize),
    /// A space glyph, or a gap as wide as one between two glyphs.
    Space,
    /// The end of a printed line or page, and the stream's two ends.
    Break,
}

/// Each link's rects as `(page index, rect)`, one per printed line, or `None` when its text
/// was not found where it belongs.
pub(crate) fn find(glyphs: &[Glyph], links: &[PrintedLink]) -> Vec<Option<Vec<(usize, Rect)>>> {
    let units = units(glyphs);
    let mut from = 0;
    links
        .iter()
        .map(|link| {
            // Whitespace at the link's edges is printed beside its text, not as part of it.
            let mut text = tokens(&link.text);
            let mut before = tokens(&link.before);
            let mut after = tokens(&link.after);
            if text.first() == Some(&Token::Gap) {
                text.remove(0);
                if before.last() != Some(&Token::Gap) {
                    before.push(Token::Gap);
                }
            }
            if text.last() == Some(&Token::Gap) {
                text.pop();
                if after.first() != Some(&Token::Gap) {
                    after.insert(0, Token::Gap);
                }
            }
            if text.is_empty() {
                return None;
            }
            let (end, matched) = (from..units.len()).find_map(|start| {
                let (end, matched) = forward(&units, start, &text, false)?;
                backward(&units, start, &before)?;
                forward(&units, end, &after, true)?;
                Some((end, matched))
            })?;
            from = end;
            Some(rects(glyphs, &matched))
        })
        .collect()
}

/// Characters a glyph or a link's text may hold that draw nothing.
fn invisible(character: char) -> bool {
    matches!(
        character,
        '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'
    )
}

/// Whether `next` starts another printed line than `previous`: another page, a baseline
/// further away than a third of the glyph's height, or a step back to the left.
fn breaks_between(previous: &Glyph, next: &Glyph) -> bool {
    let (x, y) = previous.origin;
    let (next_x, next_y) = next.origin;
    previous.page != next.page
        || (next_y - y).abs() > previous.rect.height().max(1.0) / 3.0
        || next_x < x - 0.5
}

/// Whether there is room between two glyphs on a line, where each glyph's box is its advance
/// and the next starts where it ends: a space left undrawn (Skia draws none after an emoji, in
/// the emoji's font), text in another table cell, or an inline code's padding. A space is a
/// sixth of the glyph's height and kerning a fraction of that, so a tenth tells them apart.
fn gap_between(previous: &Glyph, next: &Glyph) -> bool {
    next.rect.x0 - previous.rect.x1 > previous.rect.height() / 10.0
}

fn units(glyphs: &[Glyph]) -> Vec<Unit> {
    let mut units = Vec::with_capacity(glyphs.len() + glyphs.len() / 8 + 2);
    units.push(Unit::Break);
    for (index, glyph) in glyphs.iter().enumerate() {
        if let Some(previous) = index.checked_sub(1).map(|previous| &glyphs[previous]) {
            if breaks_between(previous, glyph) {
                units.push(Unit::Break);
            } else if gap_between(previous, glyph) {
                units.push(Unit::Space);
            }
        }
        for character in glyph.text.chars().filter(|&c| !invisible(c)) {
            units.push(if character.is_whitespace() {
                Unit::Space
            } else {
                Unit::Char(character, index)
            });
        }
    }
    units.push(Unit::Break);
    units
}

/// Text as characters and gaps (any run of whitespace).
#[derive(Debug, PartialEq)]
enum Token {
    Char(char),
    Gap,
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    for character in text.chars().filter(|&c| !invisible(c)) {
        if !character.is_whitespace() {
            tokens.push(Token::Char(character));
        } else if tokens.last() != Some(&Token::Gap) {
            tokens.push(Token::Gap);
        }
    }
    tokens
}

/// `tokens` matched from `units[at]` on: the index past them and the glyphs of their
/// characters. `glued`: a character comes just before (so a line break may come first).
fn forward(
    units: &[Unit],
    mut at: usize,
    tokens: &[Token],
    mut glued: bool,
) -> Option<(usize, Vec<usize>)> {
    let mut glyphs = Vec::with_capacity(tokens.len());
    for token in tokens {
        match token {
            Token::Gap => {
                let start = at;
                while matches!(units.get(at), Some(Unit::Space | Unit::Break)) {
                    at += 1;
                }
                if at == start {
                    return None;
                }
                glued = false;
            }
            Token::Char(expected) => {
                if glued {
                    while units.get(at) == Some(&Unit::Break) {
                        at += 1;
                    }
                }
                match units.get(at) {
                    Some(&Unit::Char(character, glyph)) if character == *expected => {
                        glyphs.push(glyph);
                        at += 1;
                        glued = true;
                    }
                    _ => return None,
                }
            }
        }
    }
    Some((at, glyphs))
}

/// `tokens` matched backwards, ending just before `units[end]`, which is a character.
fn backward(units: &[Unit], end: usize, tokens: &[Token]) -> Option<()> {
    let mut at = end;
    let mut glued = true;
    for token in tokens.iter().rev() {
        match token {
            Token::Gap => {
                let start = at;
                while at > 0 && matches!(units[at - 1], Unit::Space | Unit::Break) {
                    at -= 1;
                }
                if at == start {
                    return None;
                }
                glued = false;
            }
            Token::Char(expected) => {
                if glued {
                    while at > 0 && units[at - 1] == Unit::Break {
                        at -= 1;
                    }
                }
                match at.checked_sub(1).map(|index| units[index]) {
                    Some(Unit::Char(character, _)) if character == *expected => {
                        at -= 1;
                        glued = true;
                    }
                    _ => return None,
                }
            }
        }
    }
    Some(())
}

/// One rect per printed line the `matched` glyphs are on, as `(page index, rect)`.
fn rects(glyphs: &[Glyph], matched: &[usize]) -> Vec<(usize, Rect)> {
    let mut rects: Vec<(usize, Rect)> = Vec::new();
    let mut previous: Option<usize> = None;
    for &index in matched {
        let glyph = &glyphs[index];
        match (previous, rects.last_mut()) {
            (Some(last), Some((_, rect))) if !breaks_between(&glyphs[last], glyph) => {
                *rect = rect.union(glyph.rect);
            }
            _ => rects.push((glyph.page, glyph.rect)),
        }
        previous = Some(index);
    }
    rects
}

#[cfg(test)]
mod tests {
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
        assert_eq!(
            found(&["name|site|end"], &["\n[site]\n"]),
            [Some(vec!["0:50-90@697".into()])]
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
}
