use ropey::Rope;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete, UnicodeSegmentation};

use crate::backspace_length::backspace_length;
use crate::{CaretDirection, EditorError};

/// Why a coordinate was refused; the mirror is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorError {
    OutOfRange,
    /// A UTF-8 offset inside a scalar, or a UTF-16 offset between a surrogate pair.
    SplitCharacter,
    /// Start after end.
    Reversed,
    /// A change made against a revision other than the one the mirror is at: the host applied
    /// changes out of order, or missed one.
    StaleRevision,
}

/// How far past its target a slice may run to reach a blank line, in slices.
const SLICE_REACH: usize = 10;

/// One engine change in the host's UTF-16 coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MirrorEdit {
    /// The replaced range of the previous display, in UTF-16 units.
    pub start: usize,
    pub end: usize,
    /// UTF-16 units inserted at `start`.
    pub inserted_utf16: usize,
    /// The resulting selection, in UTF-16 units of the new display.
    pub selection_start: usize,
    pub selection_end: usize,
    /// How many UTF-16 units earlier the same edit could equally have been spelled, when it is a
    /// pure insertion or deletion inside a run the engine's smallest-change report slid to the
    /// right ("a" typed at the start of "aa" is reported at 2, and could be at 0, 1 or 2): the
    /// text is the same at `start - slack ..= start`. 0 for any other edit.
    pub slack: usize,
}

/// Longest run, in scalars, measured for [`MirrorEdit::slack`]; a longer run is cut here.
const SLACK_REACH: usize = 1024;

/// The host's copy of the engine's display text, kept in step by applying each
/// accepted change. The engine speaks display UTF-8 bytes; platform text views
/// speak UTF-16 units, so every change and selection is converted here in
/// logarithmic time (a rope, not a scan), once, instead of in each renderer.
#[derive(Debug, Clone, Default)]
pub struct DisplayMirror {
    rope: Rope,
    /// The engine revision the text is at, for a host that tells the mirror
    /// ([`set_revision`](Self::set_revision)); [`apply_change_at`](Self::apply_change_at) checks it.
    revision: Option<u64>,
}

impl DisplayMirror {
    pub fn new(display: &str) -> Self {
        Self {
            rope: Rope::from_str(display),
            revision: None,
        }
    }

    pub fn reset(&mut self, display: &str) {
        self.rope = Rope::from_str(display);
    }

    /// Record the engine revision the text is at (after a reset, a selection change or any other
    /// step that advanced it without changing the text).
    pub fn set_revision(&mut self, revision: u64) {
        self.revision = Some(revision);
    }

    pub fn revision(&self) -> Option<u64> {
        self.revision
    }

    pub fn byte_len(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn utf16_len(&self) -> usize {
        self.rope.len_utf16_cu()
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn byte_to_utf16(&self, byte: usize) -> Result<usize, MirrorError> {
        let char_index = self
            .rope
            .try_byte_to_char(byte)
            .map_err(|_| MirrorError::OutOfRange)?;
        if self.rope.char_to_byte(char_index) != byte {
            return Err(MirrorError::SplitCharacter);
        }
        Ok(self.rope.char_to_utf16_cu(char_index))
    }

    pub fn utf16_to_byte(&self, unit: usize) -> Result<usize, MirrorError> {
        let char_index = self
            .rope
            .try_utf16_cu_to_char(unit)
            .map_err(|_| MirrorError::OutOfRange)?;
        if self.rope.char_to_utf16_cu(char_index) != unit {
            return Err(MirrorError::SplitCharacter);
        }
        Ok(self.rope.char_to_byte(char_index))
    }

    /// The text of a UTF-16 range, for a host that must repaint a region.
    pub fn slice_utf16(&self, start: usize, end: usize) -> Result<String, MirrorError> {
        if start > end {
            return Err(MirrorError::Reversed);
        }
        let from = self.utf16_to_byte(start)?;
        let to = self.utf16_to_byte(end)?;
        Ok(self.rope.byte_slice(from..to).to_string())
    }

    /// Where a render slice starting at `from` ends (UTF-16 units): just after the line before the
    /// first blank line at or past `chars` units on, else after the next line end, else the end of
    /// the text. A blank line ends every block that spans lines (a table, a paragraph, an inline
    /// mark), so a slice never cuts one in two: the engine reports a table only from the slice it
    /// starts in. A text with no blank line within ten slices keeps whole lines. Always on a
    /// scalar boundary, never behind `from`'s target by more than a line.
    pub fn slice_end(&self, from: usize, chars: usize) -> Result<usize, MirrorError> {
        let len = self.utf16_len();
        if from > len {
            return Err(MirrorError::OutOfRange);
        }
        let target = from.saturating_add(chars);
        if target >= len {
            return Ok(len);
        }
        let reach = target.saturating_add(chars.saturating_mul(SLICE_REACH));
        // A blank line: "\n\n" whose first newline is at or after `target - 1`.
        let first = self.rope.utf16_cu_to_char(target.saturating_sub(1));
        let mut unit = self.rope.char_to_utf16_cu(first);
        let mut previous_newline = false;
        for c in self.rope.chars_at(first) {
            if unit > reach {
                break;
            }
            if c == '\n' && previous_newline {
                // `unit` is the second newline; the slice ends after the first.
                return Ok(unit);
            }
            previous_newline = c == '\n';
            unit += c.len_utf16();
        }
        // No blank line within reach: whole lines, from `target` on.
        let from_char = self.rope.utf16_cu_to_char(target);
        let mut unit = self.rope.char_to_utf16_cu(from_char);
        for c in self.rope.chars_at(from_char) {
            unit += c.len_utf16();
            if c == '\n' {
                return Ok(unit);
            }
        }
        Ok(len)
    }

    /// Whether the display starts with exactly `prefix` (bytes, not Unicode equivalence); the
    /// prefix's length in UTF-16 units when it does. A host that showed a long note's first
    /// screens before its session existed keeps them only when this holds.
    pub fn begins_with(&self, prefix: &str) -> Option<usize> {
        let head = self.rope.get_byte_slice(..prefix.len())?;
        (head == prefix).then(|| prefix.encode_utf16().count())
    }

    /// [`MirrorEdit::slack`] of the edit that turned `before` into the current rope: `[first,
    /// last)` scalars replaced by `inserted` scalars. Sliding the edit left by `m` scalars gives
    /// the same text exactly when, for every step up to `m`, the scalar the edit's new end passes
    /// equals the one its old end passes.
    fn slack(&self, before: &Rope, first: usize, last: usize, inserted: usize) -> usize {
        if first != last && inserted != 0 {
            return 0;
        }
        let mut run = 0;
        while run < first.min(SLACK_REACH)
            && self.rope.char(first + inserted - run - 1) == before.char(last - run - 1)
        {
            run += 1;
        }
        before.char_to_utf16_cu(first) - before.char_to_utf16_cu(first - run)
    }

    /// Where a key replays on the engine, at the engine's caret: `view` is the range UIKit-style
    /// input asked to replace on the view's frozen text, `view_selection` the selection that view
    /// had, `engine_selection` the engine's now (all UTF-16), `deleted` the frozen text of `view`
    /// when the key's text is empty (a deletion), else `None`. The frozen view's selection never moved; the engine's moved on with the keys before
    /// this one, so the two cannot share widths.
    ///
    /// A deletion tied to the selection (Backspace or forward delete at a caret, or over the
    /// selected range) is the engine's own: the selection when the engine has one, else one
    /// extended grapheme before (after, for a forward delete) the engine's caret, never the width
    /// the view saw; backward, only what `backspace_length` takes of it. A delete of more than one grapheme at a caret (Option-Backspace) is a word
    /// delete: the engine's word before (after) its caret on that line, with the spaces between.
    /// Any other key keeps its offset from the view's selection, clamped to the text and shrunk
    /// to scalar boundaries.
    pub fn at_caret(
        &self,
        view: (usize, usize),
        view_selection: (usize, usize),
        engine_selection: (usize, usize),
        deleted: Option<&str>,
    ) -> (usize, usize) {
        if let Some(deleted) = deleted {
            if let Some(range) =
                self.selection_delete(view, view_selection, engine_selection, deleted)
            {
                return range;
            }
        }
        let len = self.utf16_len();
        let shifted = |at: usize, from: usize, to: usize| {
            (to as i64 + at as i64 - from as i64).clamp(0, len as i64) as usize
        };
        let mut start = shifted(view.0, view_selection.0, engine_selection.0);
        let mut end = shifted(view.1, view_selection.1, engine_selection.1);
        while start < end && self.utf16_to_byte(start).is_err() {
            start += 1;
        }
        while end > start && self.utf16_to_byte(end).is_err() {
            end -= 1;
        }
        // An empty range may sit inside a pair (a stale caret): step it back onto the boundary.
        while end == start && self.utf16_to_byte(start).is_err() {
            (start, end) = (start - 1, end - 1);
        }
        (start, end.max(start))
    }

    /// The engine's range for a key deletion tied to the view's selection, if `view` is one.
    fn selection_delete(
        &self,
        view: (usize, usize),
        view_selection: (usize, usize),
        engine_selection: (usize, usize),
        deleted: &str,
    ) -> Option<(usize, usize)> {
        let collapsed = view_selection.0 == view_selection.1;
        let backward = view.0 < view.1
            && if collapsed {
                view.1 == view_selection.1
            } else {
                view == view_selection
            };
        let forward = collapsed && view.0 < view.1 && view.0 == view_selection.0;
        if !backward && !forward {
            return None;
        }
        if engine_selection.0 != engine_selection.1 {
            return Some(engine_selection);
        }
        let caret = engine_selection.0;
        let direction = if backward {
            CaretDirection::Backward
        } else {
            CaretDirection::Forward
        };
        let byte = self.utf16_to_byte(caret).ok()?;
        let word = collapsed && deleted.graphemes(true).nth(1).is_some();
        let stop = match word.then(|| self.word_stop(byte, direction)).flatten() {
            Some(stop) => stop,
            None => {
                let stop = grapheme_stop(&self.rope, byte, direction).ok()?;
                if backward {
                    let cluster = self.rope.byte_slice(stop..byte).to_string();
                    byte - backspace_length(&cluster)
                } else {
                    stop
                }
            }
        };
        let other = self.byte_to_utf16(stop).ok()?;
        Some(if backward {
            (other, caret)
        } else {
            (caret, other)
        })
    }

    /// Where a word delete from `byte` ends: the start of the last word (or punctuation run) before
    /// it on its line, spaces after it included; forward, the end of the first one after it. `None`
    /// at a line's edge, where the delete is one grapheme (the line break).
    fn word_stop(&self, byte: usize, direction: CaretDirection) -> Option<usize> {
        let blank = |segment: &str| segment.chars().all(char::is_whitespace);
        match direction {
            CaretDirection::Backward => {
                let from = self.rope.line_to_byte(self.rope.byte_to_line(byte));
                let text = self.rope.byte_slice(from..byte).to_string();
                let segments: Vec<(usize, &str)> = text.split_word_bound_indices().collect();
                let kept = segments.iter().rposition(|(_, s)| !blank(s));
                match (segments.is_empty(), kept) {
                    (true, _) => None,
                    (false, None) => Some(from),
                    (false, Some(i)) => Some(from + segments[i].0),
                }
            }
            CaretDirection::Forward => {
                let line = self.rope.byte_to_line(byte);
                let to = if line + 1 < self.rope.len_lines() {
                    self.rope.line_to_byte(line + 1)
                } else {
                    self.rope.len_bytes()
                };
                let text = self.rope.byte_slice(byte..to).to_string();
                let text = text.trim_end_matches(['\n', '\r']);
                let first = text.split_word_bound_indices().find(|(_, s)| !blank(s));
                match (text.is_empty(), first) {
                    (true, _) => None,
                    (false, None) => Some(byte + text.len()),
                    (false, Some((i, s))) => Some(byte + i + s.len()),
                }
            }
        }
    }

    /// A selection of the current display, as UTF-16 units.
    pub fn selection_utf16(&self, start: usize, end: usize) -> Result<(usize, usize), MirrorError> {
        if start > end {
            return Err(MirrorError::Reversed);
        }
        Ok((self.byte_to_utf16(start)?, self.byte_to_utf16(end)?))
    }

    /// [`apply_change`](Self::apply_change) for a change the engine made at revision `previous`,
    /// leaving the mirror at `revision`. Refused, with nothing changed, unless the mirror is at
    /// `previous`: a change applied out of order would corrupt every later offset.
    pub fn apply_change_at(
        &mut self,
        previous: u64,
        revision: u64,
        start: usize,
        end: usize,
        inserted: &str,
        selection: (usize, usize),
    ) -> Result<MirrorEdit, MirrorError> {
        if self.revision != Some(previous) {
            return Err(MirrorError::StaleRevision);
        }
        let edit = self.apply_change(start, end, inserted, selection)?;
        self.revision = Some(revision);
        Ok(edit)
    }

    /// Apply one engine change: `[start, end)` of the previous display (bytes)
    /// became `inserted`, and the resulting selection is `selection` (bytes of
    /// the new display). Nothing changes when any coordinate is refused.
    pub fn apply_change(
        &mut self,
        start: usize,
        end: usize,
        inserted: &str,
        selection: (usize, usize),
    ) -> Result<MirrorEdit, MirrorError> {
        if start > end {
            return Err(MirrorError::Reversed);
        }
        let from = self.byte_to_utf16(start)?;
        let to = self.byte_to_utf16(end)?;
        let (first, last) = (self.rope.byte_to_char(start), self.rope.byte_to_char(end));
        let before = self.rope.clone();
        self.rope.remove(first..last);
        self.rope.insert(first, inserted);
        match self.selection_utf16(selection.0, selection.1) {
            Ok((selection_start, selection_end)) => Ok(MirrorEdit {
                start: from,
                end: to,
                inserted_utf16: inserted.encode_utf16().count(),
                selection_start,
                selection_end,
                slack: self.slack(&before, first, last, inserted.chars().count()),
            }),
            Err(error) => {
                self.rope = before;
                Err(error)
            }
        }
    }
}

/// The next extended grapheme boundary from `position` in `direction`, over
/// the rope's chunks; `position` itself at the text's edge.
fn grapheme_stop(
    display: &Rope,
    position: usize,
    direction: CaretDirection,
) -> Result<usize, EditorError> {
    let length = display.len_bytes();
    if (direction == CaretDirection::Backward && position == 0)
        || (direction == CaretDirection::Forward && position == length)
    {
        return Ok(position);
    }
    let mut cursor = GraphemeCursor::new(position, length, true);
    let chunk_position = if direction == CaretDirection::Backward {
        position.saturating_sub(1)
    } else {
        position
    };
    let (mut chunk, mut chunk_start, _, _) = display.chunk_at_byte(chunk_position);
    loop {
        let result = match direction {
            CaretDirection::Backward => cursor.prev_boundary(chunk, chunk_start),
            CaretDirection::Forward => cursor.next_boundary(chunk, chunk_start),
        };
        match result {
            Ok(boundary) => return Ok(boundary.unwrap_or(position)),
            Err(GraphemeIncomplete::PreContext(end)) => {
                let (context, start, _, _) = display.chunk_at_byte(end - 1);
                cursor.provide_context(&context[..end - start], start);
            }
            Err(GraphemeIncomplete::NextChunk) => {
                (chunk, chunk_start, _, _) = display.chunk_at_byte(chunk_start + chunk.len());
            }
            Err(GraphemeIncomplete::PrevChunk) => {
                (chunk, chunk_start, _, _) = display.chunk_at_byte(chunk_start - 1);
            }
            Err(GraphemeIncomplete::InvalidOffset) => return Err(EditorError::InvalidRange),
        }
    }
}
