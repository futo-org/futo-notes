//! Where a paste ends: whether the text after the caret joins the last
//! pasted line or keeps a line of its own, and the fences and marks around
//! it.
use super::super::super::fences::leading;
use super::super::super::marks::{reopened, Opens};
use super::{is_block, is_quoted, read_alone};
use crate::lines::block::OpenFence;
use crate::lines::{block, Carry, FenceRole, Kind, Line};

/// Whether the last pasted line, `text`, is a block to the text after the
/// caret on `line`: a quote line of a plain caret line's own quote depth,
/// after other pasted lines, is not, and the text carries on in it, as in
/// the text it was cut from.
pub(super) fn ends_in_block(line: &Line, text: &str, after_others: bool) -> bool {
    let last = read_alone(text);
    let carries_on = after_others
        && matches!(last.kind, Kind::Plain { .. } | Kind::Blank)
        && matches!(line.kind, Kind::Plain { .. } | Kind::Blank)
        && last.quote == line.quote;
    is_block(&last) && !carries_on
}

/// The last pasted line, `written`, which ends with pasted `text`, joined
/// by `tail`, with the marks `opens` opens again where the pasted text
/// starts, after its markers. A bare pasted quote marker gains the space the
/// quote needs before the tail. Where nothing was pasted on the line and the
/// marks are bold, italic and strikethrough alone, the tail starts the line's
/// text and the marks open at its text, its leading whitespace left out
/// (`marks::reopened`). How far the end of the pasted text moved: the marks
/// written before it, and that space.
pub(super) fn joined_tail(written: &mut String, text: &str, opens: &Opens, tail: &str) -> usize {
    let from = written.len() - text.len();
    let start = (from + read_alone(&written[from..]).content.start).min(written.len());
    let bare_quote = is_quoted(text) && matches!(read_alone(text).kind, Kind::Blank);
    if start == written.len() && opens.emphasis_only() {
        let mut main = written.clone();
        as_written(&mut main, start, bare_quote, opens, tail);
        let spaced = bare_quote && !tail.is_empty() && !written.ends_with([' ', '\t']);
        let head = format!("{written}{}", if spaced { " " } else { "" });
        if let Some(out) = reopened(opens, &head, tail, &main) {
            *written = format!("{head}{out}");
            return opens.len() + usize::from(spaced);
        }
    }
    as_written(written, start, bare_quote, opens, tail)
}

/// `joined_tail` as main writes it: the marks at the pasted text's start
/// (`start`), the space a bare quote marker needs, then the tail.
fn as_written(
    written: &mut String,
    start: usize,
    bare_quote: bool,
    opens: &str,
    tail: &str,
) -> usize {
    written.insert_str(start, opens);
    let spaced = bare_quote
        && !tail.is_empty()
        && !written.ends_with([' ', '\t'])
        && !tail.starts_with([' ', '\t']);
    if spaced {
        written.push(' ');
    }
    written.push_str(tail);
    opens.len() + usize::from(spaced)
}

/// The tail line after closing fence `lines[closing]`, when it opens a block
/// of its own, gets an empty line before it at the fence's indent: the
/// caret's column on that line. `None` for any other tail, where the caret
/// goes to the tail's own text start, after its markers.
pub(super) fn open_line_before_tail(lines: &mut Vec<String>, closing: usize) -> Option<usize> {
    let tail = lines.len() - 1;
    if !matches!(read_alone(&lines[tail]).kind, Kind::Fence { .. }) {
        return None;
    }
    let indent = leading(&lines[closing]).to_owned();
    let column = indent.len();
    lines.insert(tail, indent);
    Some(column)
}

/// Whether the last of `lines` (read after `carry`) closes a code block.
pub(super) fn closes_block(carry: &Carry, lines: &[String]) -> bool {
    let mut carry = carry.clone();
    let mut last = None;
    for text in lines {
        last = Some(block::read_line(&mut carry, text, 0).kind);
    }
    matches!(
        last,
        Some(Kind::Fence {
            role: FenceRole::Close,
            ..
        })
    )
}

/// The fence `lines` (read after `carry`) leave open that was not open
/// before them, and its opening line's indent.
pub(super) fn open_fence(carry: &Carry, lines: &[String]) -> Option<(OpenFence, String)> {
    if carry.fence.is_some() {
        return None;
    }
    let mut carry = carry.clone();
    let mut opened = None;
    for text in lines {
        let was = carry.fence.is_some();
        block::read_line(&mut carry, text, 0);
        if !was && carry.fence.is_some() {
            opened =
                Some(text[..text.len() - text.trim_start_matches([' ', '\t']).len()].to_owned());
        }
    }
    Some((carry.fence?, opened?))
}
