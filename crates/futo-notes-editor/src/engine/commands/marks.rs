//! Inline marks cut by a line break. A mark never crosses a line, so a
//! command that breaks a line inside one closes it before the break and
//! opens it again after.
use std::fmt;
use std::mem::discriminant;
use std::ops::{Deref, Range};

use crate::lines::{block, line_spans, Carry, Line, Span, SpanKind};

/// Where a line splits for a caret at `at`, and the marks the split closes
/// on the left and opens again on the right. A caret at a mark's text start
/// splits before the mark, at its text end after it, so a mark is only
/// closed and opened again when the caret is inside its text.
pub(super) fn split(text: &str, line: &Line, spans: &[Span], at: usize) -> (usize, String, Opens) {
    let marks: Vec<&Span> = spans
        .iter()
        .filter(|span| !span.open.is_empty() && !span.close.is_empty())
        .collect();
    let mut at = at.max(line.content.start);
    for _ in 0..=marks.len() * 2 {
        let out = marks.iter().find_map(|span| {
            if span.open.end == at && span.open.start < at {
                Some(span.open.start)
            } else if span.close.start == at && span.close.end > at {
                Some(span.close.end)
            } else {
                None
            }
        });
        match out {
            Some(moved) => at = moved,
            None => break,
        }
    }
    let mut inside: Vec<&Span> = marks
        .into_iter()
        .filter(|span| span.open.end < at && at < span.close.start)
        .collect();
    inside.sort_by_key(|span| span.open.start);
    let mut opens = Opens::default();
    for span in &inside {
        if !matches!(
            span.kind,
            SpanKind::Bold | SpanKind::Italic | SpanKind::Strike
        ) {
            opens.emphasis = opens.text.len() + span.open.len();
        }
        opens.text.push_str(&text[span.open.clone()]);
    }
    let closes: String = inside
        .iter()
        .rev()
        .map(|span| &text[span.close.clone()])
        .collect();
    // Only marks opened again at the text are checked against these, and
    // only through the end of the outermost one: the rest of the line is
    // never read here.
    if let (true, Some(outer)) = (opens.emphasis_only(), inside.first()) {
        let rest = &text[at..outer.close.end];
        opens.skip = rest.len() - rest.trim_start_matches(char::is_whitespace).len();
        opens.rest = runs(spans, at + opens.skip..outer.close.end);
    }
    (at, closes, opens)
}

/// The marks a split opens again, outermost first. From `emphasis` on they
/// are bold, italic and strikethrough openers only, which read as marks only
/// where text, not a space, follows them. When they are emphasis alone,
/// `rest` is how the text after the split read on the line before it (after
/// the `skip` bytes of whitespace there, through the outermost one's end),
/// as runs.
#[derive(Default)]
pub(super) struct Opens {
    text: String,
    emphasis: usize,
    skip: usize,
    rest: Vec<Run>,
}

/// How a byte of a line reads: hidden syntax, or text in these formats
/// (one bit per mark kind holding it).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Reading {
    hidden: bool,
    formats: u16,
}

/// A stretch of bytes that read alike: its length and its reading.
type Run = (usize, Reading);

/// How the bytes in `bytes` read under `spans`, as runs: adjacent runs
/// always read differently, so two stretches read alike exactly when their
/// runs are equal. One pass over the spans and one over their sorted edges:
/// the memory is in proportion to the spans that reach `bytes`, not to the
/// bytes.
fn runs(spans: &[Span], bytes: Range<usize>) -> Vec<Run> {
    // Index 10 counts the syntax hiding a byte; 0 to 9 the spans of each
    // kind whose text (their range less their syntax) holds it.
    const HIDDEN: usize = 10;
    let kind = |kind: &SpanKind| match kind {
        SpanKind::Bold => 0,
        SpanKind::Italic => 1,
        SpanKind::Strike => 2,
        SpanKind::Code => 3,
        SpanKind::Link { .. } => 4,
        SpanKind::Url { .. } => 5,
        SpanKind::Image { .. } => 6,
        SpanKind::Wikilink { .. } => 7,
        SpanKind::Tag => 8,
        SpanKind::Escape => 9,
    };
    let clip = |range: &Range<usize>| {
        let at = |byte: usize| byte.clamp(bytes.start, bytes.end) - bytes.start;
        at(range.start)..at(range.end)
    };
    let mut edges: Vec<(usize, usize, i32)> = Vec::new();
    for span in spans {
        if span.range.end <= bytes.start || span.range.start >= bytes.end {
            continue;
        }
        let k = kind(&span.kind);
        let text = clip(&span.range);
        edges.extend([(text.start, k, 1), (text.end, k, -1)]);
        for syntax in [clip(&span.open), clip(&span.close)] {
            if syntax.start < syntax.end {
                edges.extend([
                    (syntax.start, HIDDEN, 1),
                    (syntax.end, HIDDEN, -1),
                    (syntax.start, k, -1),
                    (syntax.end, k, 1),
                ]);
            }
        }
    }
    edges.sort_unstable_by_key(|&(at, _, _)| at);
    let mut counts = [0i32; HIDDEN + 1];
    let reading = |counts: &[i32; HIDDEN + 1]| Reading {
        hidden: counts[HIDDEN] > 0,
        formats: (0..HIDDEN)
            .filter(|&k| counts[k] > 0)
            .fold(0, |formats, k| formats | 1 << k),
    };
    let mut out: Vec<Run> = Vec::new();
    let mut push = |len: usize, now: Reading| match out.last_mut() {
        Some((was, read)) if *read == now => *was += len,
        _ if len > 0 => out.push((len, now)),
        _ => {}
    };
    let mut from = 0;
    for (at, k, delta) in edges {
        if at > from {
            push(at - from, reading(&counts));
            from = at;
        }
        counts[k] += delta;
    }
    push(bytes.len() - from, reading(&counts));
    out
}

impl Opens {
    /// Whether there are openers and all are bold, italic or strikethrough.
    pub(super) fn emphasis_only(&self) -> bool {
        !self.text.is_empty() && self.emphasis == 0
    }
}

impl Deref for Opens {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Opens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// `rest`, the text after a split, with the marks `split` opens again
/// written at its text, on a new line that starts with `head` (its quote or
/// list marker), or `None` where the caller writes what main writes
/// (`main`, that whole line: the marks before `rest`). When the marks are
/// bold, italic and strikethrough alone, the new line starts at the text:
/// the whitespace `rest` starts with is left out, since before it they
/// would not read as marks (`**bold| words**` gives `**words**`, not
/// `** words**`). The line must read as main's line does (its block, quote
/// depth and indent) and every byte of the text as it read before the split
/// (hidden syntax or text, in the same formats); otherwise, and inside a
/// link label or code span, `None`.
pub(super) fn reopened(opens: &Opens, head: &str, rest: &str, main: &str) -> Option<String> {
    let text = rest.trim_start_matches(char::is_whitespace);
    if !opens.emphasis_only() || text.is_empty() {
        return None;
    }
    let line = format!("{head}{opens}{text}");
    let read = |text: &str| block::read_line(&mut Carry::default(), text, 0);
    let (now, was) = (read(&line), read(main));
    let block = discriminant(&now.kind) == discriminant(&was.kind)
        && now.quote == was.quote
        && below_quotes(&line[now.marker.clone()], now.quote)
            == below_quotes(&main[was.marker.clone()], was.quote);
    let start = head.len() + opens.len();
    let end = start + opens.rest.iter().map(|&(len, _)| len).sum::<usize>();
    let same = rest.len() - text.len() == opens.skip
        && end <= line.len()
        && runs(&line_spans(&line, &now), start..end) == opens.rest;
    (block && same).then(|| format!("{opens}{text}"))
}

/// The syntax before a line's content less its `quotes` quote markers: a
/// list or heading marker and the indent.
fn below_quotes(marker: &str, quotes: usize) -> &str {
    let mut rest = marker;
    for _ in 0..quotes {
        rest = rest.trim_start_matches([' ', '\t']);
        rest = rest.strip_prefix('>').unwrap_or(rest);
        rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest);
    }
    rest
}
