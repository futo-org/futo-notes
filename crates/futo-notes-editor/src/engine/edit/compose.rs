//! Composition: marked text over a pinned display range, committed as one
//! isolated action.
use super::super::Engine;
use super::composition_selection::ProvisionalSelection;
use super::plan::Plan;
use super::{Batch, Change};
use crate::{
    Affinity, DisplayOffset, DisplayRange, EditorError, InputAction, Revision, SourceEdit,
};

/// Marked text: a provisional overlay on a pinned display range. The note
/// does not change until it commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Marked {
    pub revision: Revision,
    pub range: DisplayRange,
    pub text: String,
    pub echoed_metadata_bytes: usize,
    pub unedited: bool,
    pub selection: Option<DisplayRange>,
}

impl Marked {
    pub(crate) fn body_text(&self) -> &str {
        &self.text[self.echoed_metadata_bytes..]
    }

    /// Whether provisional `range` lies within the marked text, its edges
    /// included.
    pub(super) fn holds(&self, range: DisplayRange) -> bool {
        self.range.start.0 <= range.start.0 && range.end.0 <= self.range.start.0 + self.text.len()
    }
}

impl Engine {
    // ---- Composition ----

    pub fn composition(&self) -> Option<&Marked> {
        self.composition.as_ref()
    }

    /// Start or update marked text. Updates keep the opening range.
    pub fn compose(
        &mut self,
        expected: Revision,
        range: DisplayRange,
        text: &str,
    ) -> Result<Marked, EditorError> {
        self.check_revision(expected)?;
        let (range, unedited) = match &self.composition {
            Some(marked) => (marked.range, false),
            None => {
                self.check_display_range(range)?;
                let range = if range.start == range.end {
                    self.outside_crlf(range)
                } else {
                    range
                };
                if self.touches_metadata(range) {
                    return Err(EditorError::InvalidRange);
                }
                let unedited = range.start != range.end
                    && self.display_slice(range.start.0..range.end.0) == text;
                (range, unedited)
            }
        };
        // Select All can include protected front matter. The overlay stays pinned
        // to that whole range, but an echoed prefix is never inserted into the body.
        let body_start = self.in_body(range).start;
        let echoed_metadata_bytes = if body_start != range.start
            && text.starts_with(&self.display_slice(range.start.0..body_start.0))
        {
            body_start.0 - range.start.0
        } else {
            0
        };
        let marked = Marked {
            revision: expected,
            range,
            text: text.to_owned(),
            echoed_metadata_bytes,
            unedited,
            selection: None,
        };
        self.composition = Some(marked.clone());
        Ok(marked)
    }

    /// Commit marked text (or `text`, when the host changed it at the end)
    /// as one isolated action. A refused acceptance keeps the marked text.
    pub fn commit_composition(
        &mut self,
        expected: Revision,
        text: Option<&str>,
        accept: &mut dyn FnMut(&SourceEdit) -> Result<(), String>,
    ) -> Result<Option<Change>, EditorError> {
        self.check_revision(expected)?;
        let Some(opening) = self.composition.clone() else {
            return Ok(None);
        };
        if let Some(text) = text {
            self.compose(expected, opening.range, text)?;
        }
        let marked = self.composition.take().expect("composition open");
        self.commit_pending_composition(&marked, accept)
            .inspect_err(|_| {
                self.composition = Some(opening);
            })
    }

    pub(crate) fn commit_marked(&mut self, batch: &mut Batch, marked: &Marked) -> Option<Plan> {
        self.commit_marked_under(batch, marked, None)
            .map(|(commit, _)| commit)
    }

    /// `commit_marked`, and where `input`, a range of the provisional
    /// display, stands after it. `None` when the commit writes nothing.
    pub(super) fn commit_marked_under(
        &mut self,
        batch: &mut Batch,
        marked: &Marked,
        input: Option<(DisplayRange, ProvisionalSelection)>,
    ) -> Option<(Plan, Option<DisplayRange>)> {
        if self.finish_unedited_composition(marked) {
            return None;
        }
        let selection = marked.selection.map(|range| {
            let provisional = self
                .provisional_range(marked, range)
                .expect("validated composition selection");
            (range, provisional)
        });
        let body = self.in_body(marked.range);
        self.adopt_marked_caret(body);
        let commit = self.plan_input(
            self.outside_crlf(body),
            marked.body_text(),
            InputAction::CompositionCommit,
        );
        let selection = selection
            .map(|(range, selection)| (range, self.planned_range(marked, &commit, selection)));
        let input = input.map(|(range, input)| (range, self.planned_range(marked, &commit, input)));
        let shown =
            (selection.is_some() || input.is_some()).then(|| self.shown_lines(marked, &commit));
        batch.work.parsed_source_bytes += commit.parsed;
        self.raw(batch, commit.range.clone(), &commit.inserted);
        // Lines that show what they showed keep every place in them.
        let kept = shown.filter(|shown| self.still_shows(shown));
        let landed = |engine: &Self, (range, planned): (DisplayRange, _)| {
            let keep = |given: DisplayOffset, mapped| match &kept {
                Some(lines) if lines.hold(given.0) => given,
                _ => mapped,
            };
            let mapped = engine.committed_range(marked, &commit, planned);
            DisplayRange {
                start: keep(range.start, mapped.start),
                end: keep(range.end, mapped.end),
            }
        };
        let input = input.map(|input| landed(self, input));
        self.caret_at(commit.caret);
        if let Some((provisional, selection)) = selection {
            let mut mapped = landed(self, (provisional, selection));
            mapped.end.0 = mapped.end.0.max(mapped.start.0);
            self.land_composition_selection(marked, provisional, mapped);
        }
        Some((commit, input))
    }

    /// Marked text over a collapsed range elsewhere than the selection is
    /// typing at that caret: the selection moves there first, as a host's
    /// selection would, on the side of hidden marks typing takes there.
    pub(crate) fn adopt_marked_caret(&mut self, range: DisplayRange) {
        if range.start == range.end && range != self.selection {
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

    pub fn cancel_composition(&mut self, expected: Revision) -> Result<(), EditorError> {
        self.check_revision(expected)?;
        self.composition = None;
        Ok(())
    }
}
