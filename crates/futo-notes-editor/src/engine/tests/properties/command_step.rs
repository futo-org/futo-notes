//! A paragraph key, a toolbar block command, a code block command or a
//! clipboard action at the selection, with properties 3 and 4 checked. A
//! paste, Enter, Shift+Enter, the divider and the table also keep every
//! byte outside their reach (`kept_outside`), besides what Enter rewrites in
//! a list (`enter_rewrites.rs`) and the whitespace a split inside bold,
//! italic or strikethrough leaves out before the marks it opens again.
use super::enter_rewrites::enter_rewrites;
use super::*;
use crate::lines::{Span, SpanKind};
use std::ops::Range;

/// Pasted texts: lines, blocks, fences, table syntax and line endings.
const PASTED: &[&str] = &[
    "x",
    "a b\n",
    "x\ny",
    "\t\r\n",
    "- a\n  - b",
    "# h\n>\nz",
    "> q\n> r",
    "```\ncode",
    "~~~\nx\n~~~",
    "|---|---|",
    "| a | b |\r\n| c |",
    "1. one\r\n2) two",
    "**b** [l](u)\n*i",
    "---",
];

/// The source a command writing at display `range` may rewrite: its reach
/// (`plan_cleared`, which takes the code blocks `block_reach` takes) from
/// the start of the line it starts on, through that line's marker when the
/// reach starts before its content (a pasted block takes the caret line's
/// quote, list or heading marker, indent or blank line's whitespace; a
/// divider's or fence's text is no marker).
fn reach(engine: &Engine, range: DisplayRange) -> Range<usize> {
    let plan = engine.plan_cleared(engine.outside_crlf(range));
    let first = engine.line_of(plan.range.start);
    let start = engine.line_start(first);
    let line = &engine.line(first).line;
    let marker = match line.kind {
        Kind::Divider | Kind::Fence { .. } => 0,
        _ => line.content.start,
    };
    start..plan.range.end.max(start + marker)
}

/// What a command may rewrite: its reach, what Enter rewrites besides it
/// (`enter_rewrites`), and the whitespace a split inside emphasis leaves
/// out (`dropped_space`).
struct Rewritten {
    reach: Range<usize>,
    besides: Vec<Range<usize>>,
    dropped: Range<usize>,
}

/// Whether every byte of `before` outside what the command may rewrite
/// survives in `after`, in order: the command may write between them (marks
/// opened again, a fence lengthened, an escape, a bumped number) but removes
/// none.
fn kept_outside(rewritten: &Rewritten, before: &str, after: &str) -> bool {
    let mut written = after.chars();
    before
        .char_indices()
        .filter(|(at, _)| {
            !rewritten.reach.contains(at)
                && !rewritten.dropped.contains(at)
                && !rewritten.besides.iter().any(|range| range.contains(at))
        })
        .all(|(_, wanted)| written.any(|found| found == wanted))
}

/// What a split at source offset `at` inside bold, italic or strikethrough
/// alone may leave out (block-commands.md).
#[derive(Clone, Debug, PartialEq)]
struct Droppable {
    /// The whitespace after `at`.
    space: Range<usize>,
    /// What the new line then holds: the marks opened again and the text.
    starts: String,
    /// The first line the command may rewrite (its reach's), which the lines
    /// before keep in place.
    first_line: usize,
    /// The lines after the split line, which a split keeps as lines (Enter
    /// may renumber them, so their bytes can change).
    lines_after: usize,
}

/// `Droppable` at `at`; `None` anywhere else, a link label or code span
/// included.
fn droppable(engine: &Engine, reach: &Range<usize>) -> Option<Droppable> {
    let at = reach.end;
    let index = engine.line_of(at);
    let entry = engine.line(index);
    let local = at - engine.line_start(index);
    let body = entry.body();
    let mut inside: Vec<&Span> = entry
        .spans
        .iter()
        .filter(|span| {
            !span.open.is_empty()
                && !span.close.is_empty()
                && span.open.end < local
                && local < span.close.start
        })
        .collect();
    inside.sort_by_key(|span| span.open.start);
    let emphasis = |span: &&Span| {
        matches!(
            span.kind,
            SpanKind::Bold | SpanKind::Italic | SpanKind::Strike
        )
    };
    if inside.is_empty() || !inside.iter().all(emphasis) {
        return None;
    }
    let rest = body.get(local..)?;
    let space = rest
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(rest.len());
    let opens: String = inside.iter().map(|span| &body[span.open.clone()]).collect();
    let text: String = rest[space..].chars().take(3).collect();
    (space > 0).then(|| Droppable {
        space: at..at + space,
        starts: format!("{opens}{text}"),
        first_line: engine.line_of(reach.start),
        lines_after: engine.line_count() - 1 - index,
    })
}

/// The whitespace a command may have left out at `at`: `droppable`'s, only
/// when the command split the line, as `after` shows: the new line it starts
/// (the last line before the lines the split kept after it) is below the
/// first line it rewrote, and holds the marks opened again at the text.
fn dropped(droppable: Option<Droppable>, after: &str, at: usize) -> Range<usize> {
    let Some(droppable) = droppable else {
        return at..at;
    };
    let lines = after.split('\n').count();
    let new_line = lines
        .checked_sub(1 + droppable.lines_after)
        .filter(|&line| line > droppable.first_line)
        .and_then(|_| after.rsplit('\n').nth(droppable.lines_after));
    match new_line {
        Some(line) if line.contains(&droppable.starts) => droppable.space,
        _ => at..at,
    }
}

#[test]
fn only_a_split_inside_emphasis_may_leave_out_the_space_after_it() {
    let rewritten = |dropped| Rewritten {
        reach: 3..3,
        besides: Vec::new(),
        dropped,
    };
    let at = |at: usize| at..at;
    let bold = droppable(&Engine::open("**a b**"), &at(3));
    assert_eq!(
        bold,
        Some(Droppable {
            space: 3..4,
            starts: "**b**".to_owned(),
            first_line: 0,
            lines_after: 0,
        })
    );
    // A one-line paste splits nothing: the space must stay.
    let one_line = dropped(bold.clone(), "**axb**", 3);
    assert!(!kept_outside(&rewritten(one_line), "**a b**", "**axb**"));
    let split = dropped(bold, "**ax**\n**b**", 3);
    assert!(kept_outside(&rewritten(split), "**a b**", "**ax**\n**b**"));
    assert!(droppable(&Engine::open("a b"), &at(1)).is_none());
    assert!(!kept_outside(&rewritten(1..1), "a b", "axb"));
    // An untouched later line holding the same text is not the new line.
    let later = droppable(&Engine::open("**a b**\n**b**"), &at(3));
    let wrong = dropped(later.clone(), "**ax**\n**yb**\n**b**", 3);
    assert!(!kept_outside(
        &rewritten(wrong),
        "**a b**\n**b**",
        "**ax**\n**yb**\n**b**"
    ));
    let right = dropped(later, "**ax**\n**b**\n**b**", 3);
    assert!(kept_outside(
        &rewritten(right),
        "**a b**\n**b**",
        "**ax**\n**b**\n**b**"
    ));
    // Enter renumbers the item below, one digit longer: still the new line.
    let numbered = droppable(&Engine::open("8. **a\tb**\n9. c"), &at(6));
    assert_eq!(dropped(numbered, "8. **a**\n9. **b**\n10. c", 6), 6..7);
    // A one-line block pasted splits the line too: the result shows it.
    let block = droppable(&Engine::open("**a\tb**"), &at(3));
    assert_eq!(dropped(block, "**a**\n---\n**b**", 3), 3..4);
    assert!(droppable(&Engine::open("[**a b**](u)"), &at(4)).is_none());
    assert!(droppable(&Engine::open("`a b`"), &at(2)).is_none());
}

/// Paste a random text, or cut, at `range`; whether it pasted.
fn clipboard(
    engine: &mut Engine,
    range: DisplayRange,
    random: &mut Random,
) -> (Option<crate::ViewChange>, String, bool) {
    let revision = engine.revision();
    if random.below(4) == 0 {
        let (_, change) = engine.cut_markdown(revision, range, &mut ok).unwrap();
        return (change, format!("cut {range:?}"), false);
    }
    let text = random.pick(PASTED);
    let change = match engine.paste_markdown(revision, range, text, &mut ok) {
        // A paste across table cells is refused and changes nothing.
        Err(crate::EditorError::UnrepresentableFormat) => None,
        change => change.unwrap(),
    };
    (change, format!("paste {text:?} at {range:?}"), true)
}

/// A random toolbar block command at `range`; whether it writes the lines
/// around it (the divider and the table).
fn block_command(
    engine: &mut Engine,
    range: DisplayRange,
    random: &mut Random,
) -> (Option<crate::ViewChange>, String, bool) {
    use crate::BlockCommand;
    let revision = engine.revision();
    let level = random.below(7) as u8;
    let command = [
        BlockCommand::Heading(level),
        BlockCommand::ToggleHeading(level.max(1)),
        BlockCommand::Quote,
        BlockCommand::Indent,
        BlockCommand::Outdent,
        BlockCommand::Divider,
        BlockCommand::ToggleTask,
        BlockCommand::BulletList,
        BlockCommand::OrderedList,
        BlockCommand::TaskList,
        BlockCommand::CodeBlock,
        BlockCommand::WrapCodeBlock,
        BlockCommand::OpenLineBeforeCodeBlock,
        BlockCommand::OpenLineAfterCodeBlock,
        BlockCommand::OpenCodeLineBelow,
        BlockCommand::OpenCodeLineAbove,
        BlockCommand::OpenLineAfterTable,
        BlockCommand::Table {
            rows: 1 + random.below(3) as u16,
            columns: 1 + random.below(3) as u16,
        },
    ][random.below(18)];
    (
        engine.block(revision, range, command, &mut ok).unwrap(),
        format!("command {command:?} at {range:?}"),
        matches!(command, BlockCommand::Divider | BlockCommand::Table { .. }),
    )
}

/// A paragraph key or toolbar block command at the selection, through the
/// command families and the guard. Properties 3 and 4 hold for commands as
/// for typing; a cancelled command changes nothing.
pub(super) fn command_step(
    engine: &mut Engine,
    model: &mut Model,
    view: &mut View,
    random: &mut Random,
) -> String {
    use crate::ParagraphKey;
    let revision = engine.revision();
    let before = state(engine);
    let groups = engine.history.undo.len();
    let range = engine.selection();
    let reach = reach(engine, range);
    let enter_besides = enter_rewrites(engine, &reach);
    let droppable = droppable(engine, &reach);
    let (change, name, writes, enter) = if random.below(6) == 0 {
        // A host's tap on a block's header: selects it as one object.
        let selected = engine.select_code_block(revision, range.start);
        assert_eq!(selected.is_ok(), engine.selected_block().is_some());
        (None, format!("select block at {range:?}"), false, false)
    } else if random.below(4) == 0 {
        let (change, name, pasted) = clipboard(engine, range, random);
        (change, name, pasted, false)
    } else if random.below(2) == 0 {
        let key = [
            ParagraphKey::Enter,
            ParagraphKey::ShiftEnter,
            ParagraphKey::Backspace,
            ParagraphKey::BackspaceJoiningHeading,
            ParagraphKey::PairedBackspace,
            ParagraphKey::Delete,
            ParagraphKey::Tab,
            ParagraphKey::ShiftTab,
        ][random.below(8)];
        let enter = matches!(key, ParagraphKey::Enter | ParagraphKey::ShiftEnter);
        (
            engine.key(revision, range, key, &mut ok).unwrap(),
            format!("key {key:?} at {range:?}"),
            enter,
            enter,
        )
    } else {
        let (change, name, writes) = block_command(engine, range, random);
        (change, name, writes, false)
    };
    if writes {
        let after = engine.source_text();
        let rewritten = Rewritten {
            dropped: dropped(droppable, &after, reach.end),
            reach,
            besides: if enter { enter_besides } else { Vec::new() },
        };
        assert!(
            kept_outside(&rewritten, &before.source, &after),
            "{name} removed text outside its reach {:?} and {:?}: {:?} to {after:?}",
            rewritten.reach,
            rewritten.besides,
            before.source
        );
    }
    match change {
        // A table key that only moves the selection.
        Some(change) if change.revision == revision => {
            assert!(change.inserted.is_empty(), "{name} moved only");
            assert_eq!(engine.source_text(), before.source, "{name} moved only");
            assert_eq!(engine.history.undo.len(), groups, "{name} moved only");
        }
        Some(change) => {
            apply_view_change(view, &change);
            assert_eq!(change.revision, engine.revision(), "{name}");
            model.edited(engine, before, groups);
        }
        None => {
            assert_eq!(engine.revision(), revision, "{name} changed nothing");
            assert_eq!(
                engine.source_text(),
                before.source,
                "{name} changed nothing"
            );
        }
    }
    name
}
