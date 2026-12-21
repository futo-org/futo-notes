use super::super::Engine;
use super::compose::Marked;
use super::composition_projection::Provisional;
use super::plan::Plan;
use crate::{Affinity, DisplayOffset, DisplayRange, EditorError, Revision};

pub(super) struct ProvisionalSelection {
    range: DisplayRange,
    first: Provisional,
    last: Provisional,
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
        let last = self.provisional_at(marked, range.end.0, false);
        Ok(ProvisionalSelection {
            range,
            first: first.ok_or(EditorError::InvalidRange)?,
            last: last.ok_or(EditorError::InvalidRange)?,
        })
    }

    pub(super) fn committed_range(
        &self,
        marked: &Marked,
        commit: &Plan,
        footprint: (usize, usize, usize),
        selection: ProvisionalSelection,
    ) -> DisplayRange {
        DisplayRange {
            start: DisplayOffset(self.committed_at(
                marked,
                commit,
                footprint,
                selection.first,
                selection.range.start.0,
            )),
            end: DisplayOffset(self.committed_at(
                marked,
                commit,
                footprint,
                selection.last,
                selection.range.end.0,
            )),
        }
    }

    /// Passive unmarking bypasses planning, which can normalize boundaries or apply carried formats.
    pub(super) fn finish_unedited_composition(&mut self, marked: &Marked) -> bool {
        if !marked.unedited {
            return false;
        }
        if let Some(selection) = marked.selection {
            self.land_composition_selection(selection);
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

    pub(super) fn land_composition_selection(&mut self, range: DisplayRange) {
        let range = self.outside_metadata(self.outside_crlf(range));
        if self.selection == range {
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
