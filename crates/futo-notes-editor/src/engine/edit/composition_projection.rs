use super::super::Engine;
use super::compose::Marked;
use super::plan::Plan;

/// An offset in the provisional display, before the commit: a source offset
/// before or after the marked text, or a byte of the marked text.
pub(super) enum Provisional {
    Before(usize),
    /// `origin` is the source offset the marked text opens at, past the
    /// hidden marks there; `high` as in `provisional_at`.
    Marked {
        origin: usize,
        byte: usize,
        high: bool,
    },
    Flattened {
        origin: usize,
        text: String,
        byte: usize,
        high: bool,
    },
    After(usize),
    /// `After` a source offset whose markup the commit rewrites: what shows
    /// from the marked text to it, and `next`, the character it starts.
    Beside {
        source: usize,
        lead: String,
        next: String,
    },
    /// A source offset inside what the commit writes, after it.
    Written(usize),
}

/// The provisional display of the lines a commit edits.
pub(super) struct ShownLines {
    start: usize,
    text: String,
}

impl ShownLines {
    pub(super) fn hold(&self, at: usize) -> bool {
        (self.start..=self.start + self.text.len()).contains(&at)
    }
}

impl Engine {
    /// What the lines `commit` edits show before it, marked text in place.
    pub(super) fn shown_lines(&self, marked: &Marked, commit: &Plan) -> ShownLines {
        let (mstart, mend) = (marked.range.start.0, marked.range.end.0);
        let first = self.line_of(commit.range.start.min(self.source_bounds(mstart).0));
        let last = self.line_of(commit.range.end.max(self.source_bounds(mend).1));
        let start = self.display_of(self.line_start(first));
        // Short of the line break, so the next line is never rendered.
        let end = self.display_of(self.line_start(last)) + self.store.get(last).shown_len();
        let mut text = self.display_slice(start..mstart).to_string();
        // A table cell takes a line break as a space.
        let flat = self
            .cell_service_text(marked.range, &marked.text)
            .filter(|flat| flat.len() == marked.text.len());
        text.push_str(flat.as_deref().unwrap_or(&marked.text));
        text.push_str(&self.display_slice(mend..end.max(mend)));
        ShownLines { start, text }
    }

    /// Whether the display after the commit has `lines` as they showed.
    pub(super) fn still_shows(&self, lines: &ShownLines) -> bool {
        let end = lines.start + lines.text.len();
        self.check_display(lines.start).is_ok()
            && self.check_display(end).is_ok()
            && self.display_line(end).end == end
            && self.display_slice(lines.start..end) == lines.text
    }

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
            let origin = self.source_bounds(self.in_body(marked.range).start.0).1;
            return Some(
                match self.cell_service_position(
                    self.in_body(marked.range),
                    marked.body_text(),
                    byte,
                ) {
                    Some((text, byte)) => Provisional::Flattened {
                        origin,
                        text,
                        byte,
                        high,
                    },
                    None => Provisional::Marked { origin, byte, high },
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
    /// (standing at `at`). The commit may hide or show marks around the
    /// marked text. Source around the marked text passes through the
    /// commit's edit. The committed text ends at the caret the
    /// commit leaves (a line break written beside it, as next to a divider,
    /// is outside it): a byte `placed_at` could not place is in the source
    /// there when the text was written as given, else in the display there
    /// when it shows as given, else as far into the display
    /// from where the marked text opened as it was into the marked text.
    pub(super) fn committed_at(&self, marked: &Marked, commit: &Plan, at: Provisional) -> usize {
        let (cstart, cend) = (commit.range.start, commit.range.end);
        let written_end = cstart + commit.inserted.len();
        // At an insertion point, what was before the marked text stays before
        // what is written, and what was after it goes after.
        let before = |at: usize| {
            if at > cstart && at >= cend {
                at - cend + written_end
            } else {
                at.min(cstart)
            }
        };
        let after = |at: usize| {
            if at < cstart {
                at
            } else {
                at.max(cend) - cend + written_end
            }
        };
        let (origin, text, byte) = match &at {
            Provisional::Before(source) => return self.display_of(before(*source)),
            Provisional::After(source) => return self.display_of(after(*source)),
            Provisional::Beside { source, lead, next } => {
                let start = self.display_of(commit.caret);
                let (at, end) = (start + lead.len(), start + lead.len() + next.len());
                let shown = self.check_display(end).is_ok()
                    && self.display_slice(start..end) == format!("{lead}{next}");
                return if shown {
                    at
                } else {
                    self.display_of(after(*source))
                };
            }
            Provisional::Written(source) => return self.display_of(*source),
            Provisional::Marked { origin, byte, .. } => (*origin, marked.body_text(), *byte),
            Provisional::Flattened {
                origin, text, byte, ..
            } => (*origin, text.as_str(), *byte),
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
        let mut landed = if byte < len {
            // Text written before the hidden marks opens at the edit.
            (self.display_of(origin.min(cstart)) + byte).min(text_end)
        } else {
            text_end
        };
        while self.check_display(landed).is_err() {
            landed -= 1;
        }
        landed
    }

    /// `at` placed by `commit`, before it applies.
    pub(super) fn planned_at(
        &self,
        marked: &Marked,
        commit: &Plan,
        at: Provisional,
        high: bool,
    ) -> Provisional {
        let source = match self.placed_at(marked, commit, at) {
            Provisional::After(source) if source < commit.range.end => source,
            placed => return placed,
        };
        let at = self.display_of(source);
        let marked_end = self.in_body(marked.range).end.0;
        if at < marked_end {
            return Provisional::After(source);
        }
        let end = self.display_of(commit.range.end).max(at);
        let next = self.display_slice(at..end).chars().next();
        Provisional::Beside {
            source,
            lead: self.display_slice(marked_end..at),
            next: next.filter(|_| high).map(String::from).unwrap_or_default(),
        }
    }

    /// `at` placed by `commit`, before it applies: a byte of the marked text
    /// stands with the character it is beside (`high`: the one after it),
    /// one the commit keeps, which passes through the edit, or one it
    /// writes. Unchanged when the commit writes other characters.
    fn placed_at(&self, marked: &Marked, commit: &Plan, at: Provisional) -> Provisional {
        let (text, byte, high) = match &at {
            Provisional::Marked { byte, high, .. } => (marked.body_text(), *byte, *high),
            Provisional::Flattened {
                text, byte, high, ..
            } => (text.as_str(), *byte, *high),
            _ => return at,
        };
        if byte == text.len() && !high {
            // The committed text ends at the caret the commit leaves.
            return Provisional::Written(commit.caret);
        }
        let body = self.in_body(marked.range);
        let old = self.display_slice(body.start.0..body.end.0);
        let (start, end) = (commit.range.start, commit.range.end);
        let before = self.display_of(start).saturating_sub(body.start.0);
        let after = body.end.0.saturating_sub(self.display_of(end));
        let Some(written_end) = text.len().checked_sub(after) else {
            return at;
        };
        let kept = before <= written_end
            && before + after <= old.len()
            && old.get(..before).is_some_and(|kept| text.starts_with(kept))
            && old
                .get(old.len() - after..)
                .is_some_and(|kept| text.ends_with(kept));
        if !kept {
            return at;
        }
        let source = |at: usize| {
            let (lo, hi) = self.source_bounds(at);
            if high {
                hi
            } else {
                lo
            }
        };
        if text.is_empty() {
            return Provisional::Written(commit.caret);
        }
        if byte < before || (byte == before && !high && before > 0) {
            return Provisional::Before(source(body.start.0 + byte));
        }
        if byte > written_end || (byte == written_end && (high || before == written_end)) {
            return Provisional::After(source(body.end.0 - (text.len() - byte)));
        }
        // The written characters end the edit, short of anything it writes
        // after the caret.
        let end = commit
            .caret
            .saturating_sub(start)
            .min(commit.inserted.len());
        commit
            .inserted
            .get(..end)
            .and_then(|inserted| {
                written_at(inserted, &text[before..written_end], byte - before, high)
            })
            .map_or(at, |written| Provisional::Written(start + written))
    }
}

/// Where `byte` of `text` stands in `inserted`, which ends with `text`'s
/// characters in order with marks among them: before the character there
/// when `high` or at the start, else after the one before it.
fn written_at(inserted: &str, text: &str, byte: usize, high: bool) -> Option<usize> {
    let mut written = inserted.char_indices().rev();
    let mut found = None;
    for (at, wanted) in text.char_indices().rev() {
        let (start, _) = written.find(|(_, c)| *c == wanted)?;
        if (high || byte == 0) && at == byte {
            found = Some(start);
        } else if !high && at + wanted.len_utf8() == byte {
            found = Some(start + wanted.len_utf8());
        }
    }
    found
}
