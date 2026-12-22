use super::super::history::{Group, Record};
use super::super::Engine;
use super::{Batch, Change};
use crate::history::{typing_kind, TypingRun};
use crate::{DisplayRange, EditorError, InputAction, SourceEdit};

impl Engine {
    /// Input while marked text is pending addresses the display with the
    /// marked text in place. The marked text commits first, then the input
    /// applies as it would with nothing marked (a text service's replacement
    /// keeps what it shares with the display), or, for one explicit `run`, as
    /// typing over its range; both go through one acceptance and stay
    /// separate undo steps.
    pub(super) fn input_during_composition(
        &mut self,
        range: DisplayRange,
        text: &str,
        action: InputAction,
        run: bool,
        accept: &mut dyn FnMut(&SourceEdit) -> Result<(), String>,
    ) -> Result<Option<Change>, EditorError> {
        let marked = self.composition.clone().expect("composition pending");
        let provisional = self.provisional_range(&marked, range)?;
        let opening = self.point();
        let mut batch = Batch::default();
        let commit = self.commit_marked_under(&mut batch, &marked, Some((range, provisional)));
        let commit_records = batch.records.len();
        let after_commit = self.point();
        let mut mapped = commit.and_then(|(_, input)| input).unwrap_or(range);
        let valid = self.check_display_range(mapped).is_ok() && !self.touches_metadata(mapped);
        if !valid {
            self.revert(batch);
            self.restore(&opening);
            return Err(EditorError::InvalidRange);
        }
        if marked.selection == Some(range) && !marked.holds(range) {
            // Typing at a caret placed outside the word lands where the
            // commit fitted that caret.
            mapped = self.selection;
        }
        let mapped_in = self.outside_crlf(mapped);
        let input = if run {
            let flat = self.cell_service_text(mapped, text);
            self.plan(mapped_in, flat.as_deref().unwrap_or(text))
        } else {
            self.plan_input(mapped_in, text, action)
        };
        self.raw(&mut batch, input.range.clone(), &input.inserted);
        let Some((edit, shown, mut records)) = self.accept(batch, accept).inspect_err(|_| {
            self.restore(&opening);
        })?
        else {
            // Nothing changed, but the marked text is committed: the caret
            // finishes after the input, as it would had the text changed.
            self.restore(&opening);
            self.composition = None;
            self.caret_at(input.caret);
            return Ok(None);
        };
        self.composition = None;
        self.caret_at(input.caret);
        let input_records = records.split_off(commit_records);
        // A part that put back what it replaced is no undo step.
        let changes = |records: &[Record]| records.iter().any(|r| r.removed != r.inserted);
        self.history.redo.clear();
        let commit_changed = changes(&records);
        if commit_changed {
            self.history.undo.push(Group {
                records,
                before: opening.clone(),
                after: after_commit.clone(),
            });
        }
        if changes(&input_records) {
            self.history.undo.push(Group {
                records: input_records,
                before: after_commit,
                after: self.point(),
            });
        }
        let now = self.clock.now();
        let kind = (action == InputAction::Typing)
            .then(|| typing_kind(mapped, text, self.selection))
            .flatten();
        self.typing = kind.map(|kind| TypingRun::new(kind, self.selection, now));
        Ok(Some(self.change(edit, shown)))
    }
}
