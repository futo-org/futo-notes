//! Keys in a table. Tab, Shift+Tab and Enter move between cells (a move is
//! a selection change with no edit); entering a cell a short row lacks gives
//! the row the cells up to it, and leaving the last row appends one. A host
//! enters a cell by its row's position and column the same way.
//! Backspace and Delete at a caret never remove a pipe, the line break
//! between two of a table's lines or the one after its delimiter row.
use super::super::super::command::{Command, Edit};
use super::super::super::Engine;
use super::delimiter_row::is_delimiter_row;
use super::{Cell, Row, Table};
use crate::lines::{Kind, TableRole};
use crate::{
    CaretDirection, DisplayOffset, DisplayRange, EditorError, ParagraphKey, Revision,
    SelectionChange, SourceEdit, TableKey, TableOutcome, ViewChange,
};
use std::ops::Range;

type Accept<'a> = &'a mut dyn FnMut(&SourceEdit) -> Result<(), String>;

/// A command that only moves the selection to `selection`.
fn moved(line: usize, selection: Range<usize>) -> Command {
    Command::new(Vec::new(), line..line + 1, selection)
}

impl Engine {
    /// The paragraph keys a table claims. Enter and Shift+Enter in a cell
    /// are the table's Enter, Tab and Shift+Tab its Tab keys; Enter and Tab
    /// on a delimiter row leave it (`delimiter_row_key`). Backspace and
    /// Delete that would remove a pipe or join two of its lines do nothing,
    /// except on the delimiter row the caret is writing.
    pub(crate) fn table_key(
        &self,
        range: DisplayRange,
        key: ParagraphKey,
    ) -> Result<Option<Command>, EditorError> {
        if matches!(
            key,
            ParagraphKey::Enter | ParagraphKey::ShiftEnter | ParagraphKey::Tab
        ) {
            if let Some(command) = self.delimiter_row_key(range) {
                return Ok(Some(command));
            }
        }
        let key = match key {
            ParagraphKey::Enter | ParagraphKey::ShiftEnter => TableKey::Enter,
            ParagraphKey::Tab => TableKey::Tab,
            ParagraphKey::ShiftTab => TableKey::ShiftTab,
            ParagraphKey::Backspace
            | ParagraphKey::BackspaceJoiningHeading
            | ParagraphKey::PairedBackspace => {
                return Ok(self.kept_structure(range, CaretDirection::Backward));
            }
            ParagraphKey::Delete => {
                return Ok(self.kept_structure(range, CaretDirection::Forward));
            }
            ParagraphKey::Transpose => return Ok(None),
        };
        Ok(self.cell_key(range, key).map(|(command, _)| command))
    }

    /// A table key with display `range` in a cell, and the source bytes read
    /// to find the table. `None` outside every cell, and for Shift+Tab in
    /// the first cell (the host's).
    fn cell_key(&self, range: DisplayRange, key: TableKey) -> Option<(Command, usize)> {
        let Cell { table, row, column } = self.cell_at(range)?;
        let (rows, width) = (table.rows(), table.width);
        let command = match key {
            TableKey::Tab if column + 1 < width => enter_cell(&table, row, column + 1),
            TableKey::Tab if row + 1 < rows => enter_cell(&table, row + 1, 0),
            TableKey::Tab => append_row(&table, 0),
            TableKey::ShiftTab if column > 0 => enter_cell(&table, row, column - 1),
            TableKey::ShiftTab if row > 0 => enter_cell(&table, row - 1, width - 1),
            TableKey::ShiftTab => return None,
            // A cell holds one line: Shift+Enter moves on as Enter does.
            TableKey::Enter | TableKey::ShiftEnter if row + 1 < rows => {
                enter_cell(&table, row + 1, column)
            }
            TableKey::Enter | TableKey::ShiftEnter => append_row(&table, column),
            TableKey::ModEnter => self.leave_table(&table),
        };
        Some((command, table.read))
    }

    /// `OpenLineAfterTable`: the empty line after the table the line display
    /// `range` starts on is in (any of its lines, the delimiter row
    /// included), as Mod+Enter leaves one. `None` off a table.
    pub(in crate::engine) fn open_line_after_table(&self, range: DisplayRange) -> Option<Command> {
        let index = self.line_of(self.source_selection(range).start);
        self.table_at(index).map(|table| self.leave_table(&table))
    }

    /// The empty line after the table, written when the line after it is
    /// not already empty.
    fn leave_table(&self, table: &Table) -> Command {
        let last = table.last();
        let eol = table.ending(last);
        if last.ending.is_empty() {
            let caret = last.end + eol.len();
            return Command::new(
                vec![Edit::insert(last.end, eol)],
                last.index..last.index + 1,
                caret..caret,
            );
        }
        let next = last.next();
        if self.line(last.index + 1).body().is_empty() {
            return moved(last.index + 1, next..next);
        }
        Command::new(
            vec![Edit::insert(next, eol)],
            last.index..last.index + 1,
            next..next,
        )
    }

    /// Backspace or Delete at a collapsed caret that would remove a pipe of
    /// a table line, the line break between two lines of one table or the
    /// one after a delimiter row: the caret stays where it is. On the row
    /// the caret is writing they are ordinary text edits.
    fn kept_structure(&self, range: DisplayRange, direction: CaretDirection) -> Option<Command> {
        if range.start != range.end || (range == self.selection && self.writes_delimiter_row()) {
            return None;
        }
        let deletion = self.caret_deletion(range.start.0, direction);
        let (low, high) = (deletion.start.0, deletion.end.0);
        if low == high {
            return None;
        }
        let shown = self.display_slice(low..high);
        let source = self.source_span(low).1;
        let index = self.line_of(source);
        let entry = self.line(index);
        let kept = match shown.as_str() {
            "\n" | "\r\n" => {
                is_delimiter_row(entry)
                    || (index + 1 < self.line_count()
                        && matches!(
                            self.line(index + 1).line.kind,
                            Kind::Table {
                                role: TableRole::Delimiter | TableRole::Row,
                                ..
                            }
                        ))
            }
            "|" => {
                matches!(entry.line.kind, Kind::Table { .. })
                    && Row::read(entry, index, self.line_start(index))
                        .pipes
                        .contains(&source)
            }
            _ => false,
        };
        let caret = self.source_selection(range);
        kept.then(|| moved(index, caret))
    }

    /// Select source `range` with no edit, as a view change at the same
    /// revision.
    pub(crate) fn moved_view(
        &mut self,
        expected: Revision,
        range: Range<usize>,
    ) -> Result<ViewChange, EditorError> {
        self.move_to(expected, range)?;
        Ok(self.unchanged())
    }

    fn move_to(
        &mut self,
        expected: Revision,
        range: Range<usize>,
    ) -> Result<SelectionChange, EditorError> {
        let display = self.display_range(range);
        self.select(expected, display)
    }

    /// `table_key` on the surface: a key with the selection in a cell, as a
    /// selection move or one accepted edit. `None` outside every cell.
    pub(crate) fn press_table_key(
        &mut self,
        expected: Revision,
        key: TableKey,
        accept: Accept,
    ) -> Result<Option<TableOutcome>, EditorError> {
        self.check_revision(expected)?;
        if self.composition.is_some() {
            return Err(EditorError::CompositionActive);
        }
        let Some((command, read)) = self.cell_key(self.selection, key) else {
            return Ok(None);
        };
        self.table_step(expected, command, read, accept)
    }

    /// Put the caret in cell `column` of the header or body row at display
    /// `at`, as a table key enters a cell (`enter_cell`): a selection move
    /// when the row has the cell, else one accepted edit that gives the row
    /// empty cells up to it. `None` off a header or body row, and for a
    /// column at or past the table's count.
    pub(crate) fn enter_table_cell(
        &mut self,
        expected: Revision,
        at: DisplayOffset,
        column: usize,
        accept: Accept,
    ) -> Result<Option<TableOutcome>, EditorError> {
        self.check_revision(expected)?;
        if self.composition.is_some() {
            return Err(EditorError::CompositionActive);
        }
        let caret = DisplayRange { start: at, end: at };
        self.check_display_range(caret)?;
        let Some((table, row)) = self.row_at(caret) else {
            return Ok(None);
        };
        if column >= table.width {
            return Ok(None);
        }
        let command = enter_cell(&table, row, column);
        self.table_step(expected, command, table.read, accept)
    }

    /// A table key's or entered cell's command applied: one with no edits
    /// moves the selection; any other is one accepted edit, its view
    /// counting the `read` source bytes that found the table.
    fn table_step(
        &mut self,
        expected: Revision,
        command: Command,
        read: usize,
        accept: Accept,
    ) -> Result<Option<TableOutcome>, EditorError> {
        if command.edits.is_empty() {
            return self
                .move_to(expected, command.selection)
                .map(|moved| Some(TableOutcome::Selected(moved)));
        }
        let change = self.run(expected, |_| Ok(Some(command)), accept)?;
        Ok(change.map(|change| {
            let mut view = self.view(change);
            view.work.parsed_source_bytes += read;
            TableOutcome::Edited(Box::new(view))
        }))
    }
}

/// Select the content of cell `(row, column)`. A row that lacks the cell
/// gains empty cells up to it first, and the caret enters it; a header that
/// gains cells gives its delimiter row the same count, so the two still
/// agree.
fn enter_cell(table: &Table, row: usize, column: usize) -> Command {
    let line = table.row(row);
    if let Some(content) = line.contents.get(column) {
        return moved(line.index, content.clone());
    }
    let (at, text) = fill(line, column + 1, "  ");
    let caret = at + text.len() - 2;
    let mut edits = vec![Edit::insert(at, text)];
    let mut named = line.index..line.index + 1;
    let delimiter = table.delimiter();
    if row == 0 && delimiter.cells.len() == line.cells.len() {
        let (at, text) = fill(delimiter, column + 1, " --- ");
        edits.push(Edit::insert(at, text));
        named.end += 1;
    }
    Command::new(edits, named, caret..caret)
}

/// Where to write, and what, to give `line` cells up to `count`.
fn fill(line: &Row, count: usize, cell: &str) -> (usize, String) {
    let cells = format!("{cell}|").repeat(count - line.cells.len());
    if line.open_ended() {
        (line.end, format!("|{cells}"))
    } else {
        (line.after_last_pipe(), cells)
    }
}

/// An empty row after the last, with the caret in its cell `column`.
pub(super) fn append_row(table: &Table, column: usize) -> Command {
    let last = table.last();
    let eol = table.ending(last);
    let blank = table.blank_row();
    let (at, text, start) = if last.ending.is_empty() {
        (last.end, format!("{eol}{blank}"), last.end + eol.len())
    } else {
        (last.next(), format!("{blank}{eol}"), last.next())
    };
    let caret = start + 3 * column + 2;
    Command::new(
        vec![Edit::insert(at, text)],
        last.index..last.index + 1,
        caret..caret,
    )
}
