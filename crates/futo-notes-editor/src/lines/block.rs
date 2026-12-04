//! What each line of a note is. One pass over lines with a small carry; a line
//! never looks at a line after it, except that a delimiter row makes the line
//! directly above it a table header.
use super::fence_info::{read_fence_info, FenceInfo};
use std::{ops::Range, sync::Arc};

/// What the lines above hand to the next line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Carry {
    /// No line has been read yet: only this line can open front matter.
    pub first: bool,
    /// Front matter is open and runs until a `---` line.
    pub front_matter: bool,
    pub fence: Option<OpenFence>,
    /// Inside a table with this many header cells.
    pub table: Option<usize>,
    /// The line above starts with `|` at the top level outside a table, so a
    /// delimiter row here makes it a header with this many cells.
    pub header_above: Option<usize>,
    /// Increasing ancestor indent widths. Shared snapshots keep unchanged edits local.
    pub list_indents: Arc<Vec<usize>>,
    pub list_quote: usize,
    /// The indents of the unquoted items that hold the next line, as Indent
    /// moves an item with the lines under it: increasing, innermost last.
    pub holders: Arc<Vec<usize>>,
    /// The open fence was opened under `holders`, which hold its lines.
    pub held_fence: bool,
}

impl Carry {
    pub fn start() -> Self {
        Self {
            first: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpenFence {
    pub ch: u8,
    pub len: usize,
    /// The opening fence's leading whitespace, which a code line starting
    /// with it hides: the block is drawn at the left margin.
    pub indent: Arc<str>,
    /// The opening fence's info. Every line inside shows by it (language,
    /// name, line marks), so a change to it reads the whole block again.
    pub info: Arc<FenceInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrontMatterRole {
    Open,
    Body,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FenceRole {
    Open,
    Code,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableRole {
    Header,
    Delimiter,
    Row,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Text that is no other block. An indented plain line is drawn at its own
    /// `indent` (columns); its leading whitespace is then `marker`.
    Plain {
        indent: usize,
    },
    Blank,
    Heading {
        level: u8,
    },
    /// `-`, `*`, `+`, or digits then `.` or `)`. `marker` on the line holds
    /// indent, list marker, the space after it and a task box.
    List {
        /// Columns of the line's own leading whitespace.
        indent: usize,
        /// The marker as typed: `-`, `3)`, `10.`.
        text: Range<usize>,
        ordered: bool,
        task: Option<bool>,
    },
    Divider,
    FrontMatter(FrontMatterRole),
    Fence {
        role: FenceRole,
        /// Columns of a fence line's own leading whitespace; code lines
        /// report 0 (`OpenFence::indent`).
        indent: usize,
        /// The info string, on an opening fence only.
        info: Option<Arc<FenceInfo>>,
    },
    Table {
        role: TableRole,
        columns: usize,
    },
}

/// One line. Offsets are absolute in the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    /// The line without its ending.
    pub range: Range<usize>,
    /// Bytes of the ending: 0, 1 (`\n`) or 2 (`\r\n`).
    pub ending: usize,
    pub kind: Kind,
    pub quote: usize,
    /// Display nesting; independent of the source indent and block class.
    pub list_level: usize,
    /// Syntax before the content: quote markers, a list or heading marker and
    /// the space after it, the leading whitespace of a list or indented plain
    /// line, and on a code line the opening fence's leading whitespace.
    pub marker: Range<usize>,
    /// What inline reading applies to. Empty for blank, divider, fence,
    /// front matter and delimiter lines.
    pub content: Range<usize>,
}

impl Line {
    pub fn end(&self) -> usize {
        self.range.end + self.ending
    }
}

/// Every line of `source`, and the carry before each one. A note always has
/// at least one line; a final line ending opens one more, empty line.
#[cfg(test)]
pub(crate) fn read(source: &str) -> (Vec<Line>, Vec<Carry>) {
    let mut lines = Vec::new();
    let mut carries = Vec::new();
    let mut carry = Carry::start();
    let mut at = 0;
    loop {
        carries.push(carry.clone());
        let line = read_line(&mut carry, source, at);
        let last = line.ending == 0;
        at = line.end();
        place(&mut lines, line);
        if last {
            return (lines, carries);
        }
    }
}

/// Push `line`; a delimiter row makes the line above it a header.
pub(crate) fn place(lines: &mut Vec<Line>, line: Line) {
    if let Kind::Table {
        role: TableRole::Delimiter,
        columns,
    } = line.kind
    {
        if let Some(above) = lines.last_mut() {
            above.kind = Kind::Table {
                role: TableRole::Header,
                columns,
            };
        }
    }
    lines.push(line);
}

/// Where a line sits: its start, length without the ending, and ending.
struct Place {
    start: usize,
    len: usize,
    ending: usize,
}

impl Place {
    /// A line of `kind`; `marker` and `content` are relative to its start.
    fn line(&self, kind: Kind, quote: usize, marker: Range<usize>, content: Range<usize>) -> Line {
        Line {
            range: self.start..self.start + self.len,
            ending: self.ending,
            kind,
            quote,
            list_level: 0,
            marker: self.start + marker.start..self.start + marker.end,
            content: self.start + content.start..self.start + content.end,
        }
    }

    /// A line that is all syntax.
    fn syntax(&self, kind: Kind) -> Line {
        self.line(kind, 0, 0..self.len, self.len..self.len)
    }
}

/// The line starting at `start`, and the carry after it.
pub(crate) fn read_line(carry: &mut Carry, source: &str, start: usize) -> Line {
    let rest = &source[start..];
    let (len, ending) = match rest.find('\n') {
        Some(newline) if newline > 0 && rest.as_bytes()[newline - 1] == b'\r' => (newline - 1, 2),
        Some(newline) => (newline, 1),
        None => (rest.len(), 0),
    };
    let text = &rest[..len];
    let place = Place { start, len, ending };
    let first = std::mem::take(&mut carry.first);
    let header_above = carry.header_above.take();

    if first && text == "---" && closes_front_matter(&source[start + len..]) {
        carry.front_matter = true;
        return place.syntax(Kind::FrontMatter(FrontMatterRole::Open));
    }
    if carry.front_matter {
        let role = if text == "---" {
            carry.front_matter = false;
            FrontMatterRole::Close
        } else {
            FrontMatterRole::Body
        };
        return place.syntax(Kind::FrontMatter(role));
    }
    let line = if let Some(open) = carry.fence.clone() {
        fenced(carry, open, &place, text)
    } else {
        let mut line = read_block(carry, &place, text, header_above);
        list_level(carry, &mut line);
        line
    };
    hold(carry, &line);
    line
}

/// Which unquoted items hold the line after `line`: an item holds the lines
/// after it indented further than it, and a fence opened among them with
/// its code, up to the first line that is not (a blank line, an unindented
/// or quoted line, another block).
fn hold(carry: &mut Carry, line: &Line) {
    fn clear(carry: &mut Carry) {
        if !carry.holders.is_empty() {
            carry.holders = Arc::default();
        }
        carry.held_fence = false;
    }
    // Items not indented less than `indent` stop holding.
    fn outdent(carry: &mut Carry, indent: usize) {
        if carry.holders.last().is_some_and(|&width| width >= indent) {
            let keep = carry.holders.partition_point(|&width| width < indent);
            Arc::make_mut(&mut carry.holders).truncate(keep);
        }
    }
    match line.kind {
        Kind::Fence {
            role: role @ (FenceRole::Code | FenceRole::Close),
            ..
        } => {
            if !carry.held_fence {
                clear(carry);
            } else if role == FenceRole::Close {
                carry.held_fence = false;
            }
        }
        _ if line.quote > 0 => clear(carry),
        Kind::List { indent, .. } => {
            outdent(carry, indent);
            Arc::make_mut(&mut carry.holders).push(indent);
        }
        Kind::Plain { indent } if indent > 0 => outdent(carry, indent),
        Kind::Fence {
            role: FenceRole::Open,
            indent,
            ..
        } if indent > 0 => {
            outdent(carry, indent);
            carry.held_fence = !carry.holders.is_empty();
        }
        _ => clear(carry),
    }
}

/// Whitespace-only blanks retain a list; explicit quote markers still change
/// its quote context. An indented plain line borrows its level but never adds
/// an ancestor. Other blocks and quote-depth changes end the stack.
fn list_level(carry: &mut Carry, line: &mut Line) {
    if matches!(line.kind, Kind::Blank) && line.quote == 0 {
        return;
    }
    if line.quote != carry.list_quote {
        carry.list_indents = Arc::default();
        carry.list_quote = line.quote;
    }
    match line.kind {
        Kind::List { indent, .. } => {
            let level = carry.list_indents.partition_point(|&width| width < indent);
            line.list_level = level;
            // Reusing an identical stack also makes the usual text-only edit cheap.
            if level + 1 != carry.list_indents.len() || carry.list_indents.last() != Some(&indent) {
                let stack = Arc::make_mut(&mut carry.list_indents);
                stack.truncate(level);
                stack.push(indent);
            }
        }
        Kind::Plain { indent } if indent > 0 => {
            line.list_level = carry.list_indents.partition_point(|&width| width < indent);
        }
        Kind::Blank => {}
        _ => carry.list_indents = Arc::default(),
    }
}

/// Whether a line of exactly `---` follows in `rest`, the text after line 1:
/// only then does line 1 open front matter.
pub(crate) fn closes_front_matter(rest: &str) -> bool {
    // Only a line ending makes a `\r` before it part of the ending: the
    // note's last line keeps a lone `\r` as text.
    let mut lines = rest.split('\n').skip(1).peekable();
    while let Some(line) = lines.next() {
        let ended = lines.peek().is_some();
        let line = if ended {
            line.strip_suffix('\r').unwrap_or(line)
        } else {
            line
        };
        if line == "---" {
            return true;
        }
    }
    false
}

/// A line inside an open fence: code, or the closing fence.
fn fenced(carry: &mut Carry, open: OpenFence, place: &Place, text: &str) -> Line {
    let (indent, _) = indent(text);
    let body = text[indent..].trim_end_matches([' ', '\t']);
    let run = body.bytes().take_while(|&b| b == open.ch).count();
    let closes = run >= open.len && run == body.len();
    if closes {
        carry.fence = None;
    }
    let kind = Kind::Fence {
        role: if closes {
            FenceRole::Close
        } else {
            FenceRole::Code
        },
        indent: if closes { width(&text[..indent]) } else { 0 },
        info: None,
    };
    if closes {
        return place.syntax(kind);
    }
    let hidden = if text.starts_with(&*open.indent) {
        open.indent.len()
    } else {
        0
    };
    place.line(kind, 0, 0..hidden, hidden..place.len)
}

/// A line outside fences and front matter, read by its own text and the
/// table above it.
fn read_block(carry: &mut Carry, place: &Place, text: &str, header_above: Option<usize>) -> Line {
    let (start, len) = (place.start, place.len);
    let line = |kind, quote, marker, content| place.line(kind, quote, marker, content);
    let empty = len..len;
    let (quote, body) = quotes(text);
    let (indent_bytes, width) = indent(&text[body..]);
    let at = body + indent_bytes;
    let own = &text[at..];

    let top = quote == 0 && width == 0;
    if let Some(columns) = carry.table {
        if top && own.starts_with('|') {
            let kind = Kind::Table {
                role: TableRole::Row,
                columns,
            };
            return line(kind, 0, 0..0, 0..len);
        }
        carry.table = None;
    }

    if own.chars().all(char::is_whitespace) {
        return line(Kind::Blank, quote, 0..body, empty);
    }

    if quote == 0 {
        if let Some(opener) = fence_open(&text[..at], own) {
            return fence_opener(carry, place, opener);
        }
    }

    if top && own.starts_with('|') {
        if let Some(columns) = header_above.filter(|_| delimiter_row(own)) {
            carry.table = Some(columns);
            let kind = Kind::Table {
                role: TableRole::Delimiter,
                columns,
            };
            return line(kind, 0, 0..len, empty);
        }
        carry.header_above = Some(super::table::cells(own).len()).filter(|&cells| cells > 0);
        return line(Kind::Plain { indent: 0 }, 0, 0..0, 0..len);
    }

    if top && divider(own) {
        return line(Kind::Divider, 0, 0..len, empty);
    }

    if width == 0 {
        if let Some(level) = heading(own) {
            let marker = at + level as usize + 1;
            return line(Kind::Heading { level }, quote, 0..marker, marker..len);
        }
    }

    if let Some((marker_len, ordered)) = list_marker(own) {
        let text_range = at..at + marker_len;
        let mut content = at + marker_len + 1;
        let task = if ordered {
            None
        } else {
            task_box(&text[content..])
        };
        if task.is_some() {
            content += 4;
        }
        let kind = Kind::List {
            indent: width,
            text: start + text_range.start..start + text_range.end,
            ordered,
            task,
        };
        return line(kind, quote, 0..content, content..len);
    }

    line(Kind::Plain { indent: width }, quote, 0..at, at..len)
}

/// An opening fence's parts: its leading whitespace, the text after it,
/// and its run of fence characters.
struct Opener<'a> {
    indent: &'a str,
    own: &'a str,
    ch: u8,
    run: usize,
}

/// An opening fence, at its own indent.
fn fence_opener(carry: &mut Carry, place: &Place, opener: Opener) -> Line {
    let info = Arc::new(read_fence_info(&opener.own[opener.run..]));
    carry.fence = Some(OpenFence {
        ch: opener.ch,
        len: opener.run,
        indent: Arc::from(opener.indent),
        info: Arc::clone(&info),
    });
    place.syntax(Kind::Fence {
        role: FenceRole::Open,
        indent: width(opener.indent),
        info: Some(info),
    })
}

/// Quote depth and the byte where the quoted text starts. Each `>` counts
/// when a space, tab, another `>` or the line's end follows it; one space or
/// tab after it belongs to the marker.
fn quotes(text: &str) -> (usize, usize) {
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut at = 0;
    while bytes.get(at) == Some(&b'>') {
        match bytes.get(at + 1) {
            None | Some(b'>') => at += 1,
            Some(b' ' | b'\t') => at += 2,
            Some(_) => break,
        }
        depth += 1;
    }
    (depth, at)
}

/// Columns a tab counts for in an indent; a space counts for one.
pub(crate) const TAB_WIDTH: usize = 4;

/// Leading whitespace: its bytes and its width in columns.
fn indent(text: &str) -> (usize, usize) {
    let bytes = text
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    (bytes, width(&text[..bytes]))
}

/// The width in columns of spaces and tabs.
pub(crate) fn width(whitespace: &str) -> usize {
    whitespace
        .bytes()
        .map(|b| if b == b'\t' { TAB_WIDTH } else { 1 })
        .sum()
}

/// An opening fence: `own`, the text after the leading whitespace `indent`,
/// starts with three or more backticks or tildes.
fn fence_open<'a>(indent: &'a str, own: &'a str) -> Option<Opener<'a>> {
    let ch = *own.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let run = own.bytes().take_while(|&b| b == ch).count();
    (run >= 3).then_some(Opener {
        indent,
        own,
        ch,
        run,
    })
}

fn divider(own: &str) -> bool {
    let Some(ch) = own
        .bytes()
        .next()
        .filter(|b| matches!(b, b'-' | b'*' | b'_'))
    else {
        return false;
    };
    own.len() >= 3 && own.bytes().all(|b| b == ch)
}

fn heading(own: &str) -> Option<u8> {
    let hashes = own.bytes().take_while(|&b| b == b'#').count();
    ((1..=6).contains(&hashes) && matches!(own.as_bytes().get(hashes), Some(b' ' | b'\t')))
        .then_some(hashes as u8)
}

/// The marker's length and whether it is numbered, when a space or tab
/// follows it.
fn list_marker(own: &str) -> Option<(usize, bool)> {
    let bytes = own.as_bytes();
    let spaced = |at: usize| matches!(bytes.get(at), Some(b' ' | b'\t'));
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && spaced(1) {
        return Some((1, false));
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    (digits > 0 && matches!(bytes.get(digits), Some(b'.' | b')')) && spaced(digits + 1))
        .then_some((digits + 1, true))
}

/// `[ ]`, `[x]` or `[X]` then a space or tab, at the start of `rest`.
fn task_box(rest: &str) -> Option<bool> {
    let bytes = rest.as_bytes();
    if bytes.len() < 4 || bytes[0] != b'[' || bytes[2] != b']' || !matches!(bytes[3], b' ' | b'\t')
    {
        return None;
    }
    match bytes[1] {
        b' ' => Some(false),
        b'x' | b'X' => Some(true),
        _ => None,
    }
}

/// `|---|:--:|`: every cell is dashes with optional colons at either end.
fn delimiter_row(own: &str) -> bool {
    let cells = super::table::cells(own);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = own[cell.clone()].trim_matches([' ', '\t']);
            let inner = cell.strip_prefix(':').unwrap_or(cell);
            let inner = inner.strip_suffix(':').unwrap_or(inner);
            !inner.is_empty() && inner.bytes().all(|b| b == b'-')
        })
}
