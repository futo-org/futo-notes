use super::super::history::Group;
use super::super::Engine;
use super::{Batch, Change, Marked};
use crate::{EditorError, SourceEdit};

impl Engine {
    pub(super) fn commit_pending_composition(
        &mut self,
        marked: &Marked,
        accept: &mut dyn FnMut(&SourceEdit) -> Result<(), String>,
    ) -> Result<Option<Change>, EditorError> {
        let before = self.point();
        let deleted = self.deleted_formats(self.in_body(marked.range), marked.body_text());
        let mut batch = Batch::default();
        let Some(commit) = self.commit_marked(&mut batch, marked) else {
            return Ok(None);
        };
        let Some((edit, shown, records)) = self.accept(batch, accept).inspect_err(|_| {
            self.restore(&before);
        })?
        else {
            return Ok(None);
        };
        if marked.selection.is_none() && marked.body_text().is_empty() {
            self.keep_before_indent(commit.caret);
        }
        self.typed_table = None;
        self.writing_row = None;
        // Formats carry on from the edit, not to a caret moved elsewhere.
        let at_edit = marked.selection.is_none_or(|selection| {
            marked.holds(selection) && self.selection.start.0 == self.display_of(commit.caret)
        });
        if at_edit {
            if commit.carry.is_some() {
                self.formats = commit.carry;
            }
            self.carry_deleted(deleted);
        }
        self.typing = None;
        self.history.redo.clear();
        self.history.undo.push(Group {
            records,
            before,
            after: self.point(),
        });
        Ok(Some(self.change(edit, shown)))
    }
}
