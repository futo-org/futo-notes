use super::super::Engine;
use super::compose::Marked;
use super::plan::Plan;

/// An offset in the provisional display, before the commit: a source offset
/// before or after the marked text, or a byte of the marked text.
pub(super) enum Provisional {
    Before(usize),
    Marked(usize),
    Flattened { text: String, byte: usize },
    After(usize),
}

impl Engine {
    /// Where provisional display offset `at` stands before the commit: a
    /// source offset of the display around the marked text, or a byte of
    /// it. A selection's start (`high`) is its first character, after the
    /// hidden marks before it; its end is the last one's end, before those
    /// after it. `None` when `at` splits a character.
    pub(super) fn provisional_at(
        &self,
        marked: &Marked,
        at: usize,
        high: bool,
    ) -> Option<Provisional> {
        let (mstart, mend) = (marked.range.start.0, marked.range.end.0);
        let marked_end = mstart + marked.text.len();
        let body_start = mstart + marked.echoed_metadata_bytes;
        let old = if at < body_start {
            at
        } else if at > marked_end {
            at - marked_end + mend
        } else {
            let byte = at - body_start;
            if !marked.body_text().is_char_boundary(byte) {
                return None;
            }
            return Some(
                match self.cell_service_position(
                    self.in_body(marked.range),
                    marked.body_text(),
                    byte,
                ) {
                    Some((text, byte)) => Provisional::Flattened { text, byte },
                    None => Provisional::Marked(byte),
                },
            );
        };
        self.check_display(old).ok()?;
        let (lo, hi) = self.source_bounds(old);
        let source = if high { hi } else { lo };
        Some(if at < body_start {
            Provisional::Before(source)
        } else {
            Provisional::After(source)
        })
    }

    /// The display offset after `commit` of provisional offset `provisional`
    /// (standing at `at`), where the commit changed the display by
    /// `footprint` (start, end before, end now). The commit may hide or show
    /// marks around the marked text. Source around the marked text passes
    /// through the commit's edit. The committed text ends at the caret the
    /// commit leaves (a line break written beside it, as next to a divider,
    /// is outside it): its bytes are the source there when it was written
    /// as given, else the display there when it shows as given (kept
    /// characters keep their hidden marks).
    pub(super) fn committed_at(
        &self,
        marked: &Marked,
        commit: &Plan,
        (dstart, dold, dend): (usize, usize, usize),
        at: Provisional,
        provisional: usize,
    ) -> usize {
        let (cstart, cend) = (commit.range.start, commit.range.end);
        let written_end = cstart + commit.inserted.len();
        let shift = |at: usize, inside: usize| {
            if at <= cstart {
                at
            } else if at >= cend {
                at - cend + written_end
            } else {
                inside
            }
        };
        let (text, byte) = match &at {
            Provisional::Before(source) => return self.display_of(shift(*source, cstart)),
            Provisional::After(source) => return self.display_of(shift(*source, written_end)),
            Provisional::Marked(byte) => (marked.body_text(), *byte),
            Provisional::Flattened { text, byte } => (text.as_str(), *byte),
        };
        let len = text.len();
        let caret = commit.caret;
        if let Some(start) = caret.checked_sub(len).filter(|&start| {
            self.check_source(start).is_ok() && self.source_slice(start..caret) == text
        }) {
            return self.display_of(start + byte);
        }
        let text_end = self.display_of(commit.caret);
        if let Some(start) = text_end.checked_sub(len).filter(|&start| {
            self.check_display(start).is_ok() && self.display_slice(start..text_end) == text
        }) {
            return start + byte;
        }
        let mend = marked.range.end.0;
        let after = if mend >= dold {
            mend - dold + dend
        } else if mend <= dstart {
            mend
        } else {
            dend
        };
        let mut landed = if byte < len {
            provisional.min(after)
        } else {
            after
        }
        .min(self.display_len());
        while self.check_display(landed).is_err() {
            landed -= 1;
        }
        landed
    }
}
