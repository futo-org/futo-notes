//! Where each printed link's text is among the PDF's glyphs. A match must have the link's
//! printed context beside it (`PrintedLink::before`, `after`): the same words printed unlinked
//! elsewhere (`the docs, then [docs](…)`), or inside a word (`a` in `cat`), are passed over. A
//! context that reaches its line's edge starts (ends) with a line break, and that edge must be
//! a printed line's edge in the PDF too: a standalone `[docs](…)` line never links the `docs`
//! in `Read the docs here.` printed above it.
//!
//! Every place in the PDF a link's text and context fit is a candidate. Links with the same
//! text and context take their candidates in document order, the glyphs being in drawing
//! order (page by page, line by line), but only when there are exactly as many candidates as
//! such links: one more means the same words, with the same context, are printed unlinked
//! somewhere (two identical standalone lines, one linked; a title the same as a linked line),
//! and nothing tells which is the link, so none of them is linked. A link is also left
//! unlinked where its candidate comes before the previous link's.
//!
//! Whitespace and line breaks inside the text and context are normalized: whitespace matches
//! any run of space glyphs, wide gaps and line breaks, and a line break alone may fall between
//! two characters the page has together (a long address wrapped mid-word).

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

/// Where a link's text fits: its first unit, the index past it, and its characters' glyphs.
type Candidate = (usize, usize, Vec<usize>);

/// A link's text and context as tokens, the whitespace at the text's edges moved into the
/// context.
#[derive(Debug, PartialEq)]
struct Pattern {
    before: Vec<Token>,
    text: Vec<Token>,
    after: Vec<Token>,
}

impl Pattern {
    fn of(link: &PrintedLink) -> Option<Pattern> {
        let mut text = tokens(&link.text);
        let mut before = context(&link.before, Side::Before);
        let mut after = context(&link.after, Side::After);
        // Whitespace at the link's edges is printed beside its text, not as part of it.
        if text.first() == Some(&Token::Gap) {
            text.remove(0);
            if !matches!(before.last(), Some(Token::Gap | Token::Edge)) {
                before.push(Token::Gap);
            }
        }
        if text.last() == Some(&Token::Gap) {
            text.pop();
            if !matches!(after.first(), Some(Token::Gap | Token::Edge)) {
                after.insert(0, Token::Gap);
            }
        }
        (!text.is_empty()).then_some(Pattern {
            before,
            text,
            after,
        })
    }

    /// Every place the pattern fits in `units`, in order.
    fn candidates(&self, units: &[Unit]) -> Vec<Candidate> {
        (0..units.len())
            .filter_map(|start| {
                let (end, matched) = forward(units, start, &self.text, false)?;
                backward(units, start, &self.before)?;
                forward(units, end, &self.after, true)?;
                Some((start, end, matched))
            })
            .collect()
    }
}

/// Each link's rects as `(page index, rect)`, one per printed line, or `None` when its text
/// was not found where it belongs, or was found in more places than can be told apart.
pub(crate) fn find(glyphs: &[Glyph], links: &[PrintedLink]) -> Vec<Option<Vec<(usize, Rect)>>> {
    let units = units(glyphs);
    let patterns: Vec<Option<Pattern>> = links.iter().map(Pattern::of).collect();
    // The links sharing each pattern, in document order, and that pattern's candidates.
    let mut groups: Vec<(Vec<usize>, Vec<Candidate>)> = Vec::new();
    for (index, pattern) in patterns.iter().enumerate() {
        let Some(pattern) = pattern else { continue };
        let shared = groups
            .iter_mut()
            .find(|(members, _)| patterns[members[0]].as_ref() == Some(pattern));
        match shared {
            Some((members, _)) => members.push(index),
            None => groups.push((vec![index], pattern.candidates(&units))),
        }
    }
    let mut placed: Vec<Option<&Candidate>> = vec![None; links.len()];
    for (members, candidates) in &groups {
        if members.len() == candidates.len() {
            for (&link, candidate) in members.iter().zip(candidates) {
                placed[link] = Some(candidate);
            }
        }
    }
    let mut from = 0;
    placed
        .into_iter()
        .map(|place| {
            let (start, end, matched) = place?;
            if *start < from {
                return None;
            }
            from = *end;
            Some(rects(glyphs, matched))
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
    /// The edge of a printed line: any space glyphs, then a line break or the stream's end.
    /// Only ever first in a `before` context or last in an `after` one.
    Edge,
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// A link's context as tokens: the line break at its outer end, where it reaches its line's
/// edge (`printedLinks.ts`), is an `Edge`, which takes in the whitespace beside it.
fn context(text: &str, side: Side) -> Vec<Token> {
    match side {
        Side::Before => {
            let Some(rest) = text.strip_prefix('\n') else {
                return tokens(text);
            };
            let mut tokens = tokens(rest);
            if tokens.first() == Some(&Token::Gap) {
                tokens.remove(0);
            }
            tokens.insert(0, Token::Edge);
            tokens
        }
        Side::After => {
            let Some(rest) = text.strip_suffix('\n') else {
                return tokens(text);
            };
            let mut tokens = tokens(rest);
            if tokens.last() == Some(&Token::Gap) {
                tokens.pop();
            }
            tokens.push(Token::Edge);
            tokens
        }
    }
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
            Token::Edge => {
                while units.get(at) == Some(&Unit::Space) {
                    at += 1;
                }
                if !matches!(units.get(at), Some(Unit::Break) | None) {
                    return None;
                }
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
            Token::Edge => {
                while at > 0 && units[at - 1] == Unit::Space {
                    at -= 1;
                }
                if at > 0 && units[at - 1] != Unit::Break {
                    return None;
                }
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
mod tests;
