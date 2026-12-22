use super::super::Engine;
use super::compose::Marked;
use super::composition_projection::Provisional;
use super::plan::Plan;
use crate::{Affinity, DisplayOffset, DisplayRange, EditorError, Revision};

pub(super) struct ProvisionalSelection {
    first: Provisional,
    last: Provisional,
    collapsed: bool,
    /// Where the marked text opens, for a range that ends there: it ends with
    /// the character before, and never past this.
    opens: Option<Provisional>,
}

impl Engine {
    pub fn select_in_composition(
        &mut self,
        expected: Revision,
        range: DisplayRange,
    ) -> Result<(), EditorError> {
        self.check_revision(expected)?;
        let marked = self.composition.as_ref().ok_or(EditorError::InvalidRange)?;
        self.provisional_range(marked, range)?;
        self.composition
            .as_mut()
            .expect("composition open")
            .selection = Some(range);
        Ok(())
    }

    pub(super) fn provisional_range(
        &self,
        marked: &Marked,
        range: DisplayRange,
    ) -> Result<ProvisionalSelection, EditorError> {
        let length =
            self.display_len() - (marked.range.end.0 - marked.range.start.0) + marked.text.len();
        if range.start.0 > range.end.0 || range.end.0 > length {
            return Err(EditorError::InvalidRange);
        }
        let first = self.provisional_at(marked, range.start.0, range.start != range.end);
        let body_start = marked.range.start.0 + marked.echoed_metadata_bytes;
        let mut last = self.provisional_at(marked, range.end.0, false);
        let mut opens = None;
        if range.start.0 < range.end.0 && range.end.0 == body_start {
            let source = self.source_bounds(self.in_body(marked.range).start.0).0;
            opens = last.replace(Provisional::Before(source));
        }
        Ok(ProvisionalSelection {
            first: first.ok_or(EditorError::InvalidRange)?,
            last: last.ok_or(EditorError::InvalidRange)?,
            collapsed: range.start == range.end,
            opens,
        })
    }

    pub(super) fn planned_range(
        &self,
        marked: &Marked,
        commit: &Plan,
        selection: ProvisionalSelection,
    ) -> ProvisionalSelection {
        ProvisionalSelection {
            first: self.planned_at(marked, commit, selection.first, !selection.collapsed),
            last: self.planned_at(marked, commit, selection.last, false),
            collapsed: selection.collapsed,
            opens: selection
                .opens
                .map(|opens| self.planned_at(marked, commit, opens, false)),
        }
    }

    pub(super) fn committed_range(
        &self,
        marked: &Marked,
        commit: &Plan,
        selection: ProvisionalSelection,
    ) -> DisplayRange {
        let start = self.committed_at(marked, commit, selection.first);
        let end = self.committed_at(marked, commit, selection.last);
        let end = selection.opens.map_or(end, |opens| {
            end.min(self.committed_at(marked, commit, opens))
        });
        DisplayRange {
            start: DisplayOffset(start),
            end: DisplayOffset(end),
        }
    }

    /// Passive unmarking bypasses planning, which can normalize boundaries or apply carried formats.
    pub(super) fn finish_unedited_composition(&mut self, marked: &Marked) -> bool {
        if !marked.unedited {
            return false;
        }
        if let Some(selection) = marked.selection {
            self.land_composition_selection(marked, selection, selection);
            return true;
        }
        let keep_selection = self.selection.start == self.selection.end
            && marked.range.start.0 <= self.selection.start.0
            && self.selection.end.0 <= marked.range.end.0;
        if !keep_selection {
            self.caret_at(self.source_bounds(marked.range.end.0).0);
        }
        true
    }

    /// Land `provisional`, which stands at `range` now. One that left the
    /// marked text was placed by the user, so it is fitted out of images and
    /// off delimiter rows as `place_selection` fits it.
    pub(super) fn land_composition_selection(
        &mut self,
        marked: &Marked,
        provisional: DisplayRange,
        range: DisplayRange,
    ) {
        let range = if marked.holds(provisional) {
            range
        } else {
            self.off_delimiter_rows(self.outside_images(range))
        };
        let range = self.outside_metadata(self.outside_crlf(range));
        if self.selection == range && marked.holds(provisional) {
            return;
        }
        self.selection = range;
        self.affinity = if range.start.0 == 0 {
            Affinity::Forward
        } else {
            Affinity::Backward
        };
        self.pin = None;
        self.formats = None;
        self.block_selected = false;
    }
}
