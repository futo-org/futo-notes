//! The note reader: every line is one block, read by its own text and a small
//! carry from the lines above (fence, front matter, table and list ancestors).
//! A list line's source indent is its own leading whitespace; its display level
//! counts narrower ancestors. The one look back is
//! the table header: a delimiter row makes the line directly above it a header.
//!
//! The dialect is `docs/spec/editor/portable-core/linedown.md`; the cases are
//! `tests/fixtures/linedown/`.

pub(crate) mod block;
pub(crate) mod fence_info;
pub(crate) mod inline;
pub(crate) mod table;
pub(crate) mod url;

#[cfg(test)]
mod tests;

pub(crate) use block::{Carry, FenceRole, FrontMatterRole, Kind, Line, TableRole};
pub(crate) use fence_info::FenceInfo;
pub(crate) use inline::{reading_spans, Span, SpanKind};
use std::ops::Range;

/// A whole note's reading: its lines, the carry before each, and each line's
/// inline marks. The tests' oracle: the engine reads line by line.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    pub lines: Vec<Line>,
    pub carries: Vec<Carry>,
    pub spans: Vec<Vec<Span>>,
}

/// The inline marks of one line, by what the line is.
pub(crate) fn line_spans(source: &str, line: &Line) -> Vec<Span> {
    let text = &source[line.range.clone()];
    let base = line.range.start;
    let local = |range: &Range<usize>| range.start - base..range.end - base;
    let shift = |span: Span| shift_span(span, base);
    match &line.kind {
        Kind::Plain { .. } | Kind::Heading { .. } | Kind::List { .. } => {
            inline::read(text, local(&line.content))
                .into_iter()
                .map(shift)
                .collect()
        }
        Kind::Table {
            role: TableRole::Header | TableRole::Row,
            ..
        } => table::cells(text)
            .iter()
            .flat_map(|cell| {
                table::code_pipes(text, inline::read(text, table::trimmed(text, cell)))
            })
            .map(shift)
            .collect(),
        _ => Vec::new(),
    }
}

fn shift_span(mut span: Span, by: usize) -> Span {
    let shift = |range: &mut Range<usize>| *range = range.start + by..range.end + by;
    shift(&mut span.range);
    shift(&mut span.open);
    shift(&mut span.close);
    if let SpanKind::Image { alt, .. } = &mut span.kind {
        shift(alt);
    }
    span
}

#[cfg(test)]
impl Reading {
    pub fn new(source: &str) -> Self {
        let (lines, carries) = block::read(source);
        let spans = lines.iter().map(|line| line_spans(source, line)).collect();
        Self {
            lines,
            carries,
            spans,
        }
    }
}
