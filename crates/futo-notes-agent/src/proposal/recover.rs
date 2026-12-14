//! A proposal whose apply was cut off (the app was killed or crashed): which operations landed.
//!
//! Nothing is inferred from the notes. After each operation lands, the apply saves how many
//! had. Those are applied. The one that was under way is not applied only if it is a create,
//! edit or delete whose one note plainly shows it never ran (still as approved, or a create's
//! name still free); a rename or move under way may already have rewritten backlinks, so it,
//! like anything else, is "could not tell". The rest were never attempted. A file saved
//! without that count tells nothing: every operation is "could not tell". Once applying
//! began the proposal never waits for approval again: it is always this report.
//!
//! A recovered proposal offers no Undo. Undo's guard is exact text, and after a crash text
//! cannot prove a note is still only the agent's: another device or the user may have put
//! back an earlier text, or written the same one, while the app was down.

use futo_notes_store::LocalNoteStore;
use serde::Serialize;

use super::apply::apply_order;
use super::{to_json, Operation, Proposal};
use crate::event::{RecoveredOperation, RecoveredOutcome};

/// What the saved progress says about an interrupted apply.
pub(crate) struct Recovered {
    /// Every operation, in proposal order.
    pub operations: Vec<RecoveredOperation>,
    /// Every note an operation that landed, or may have, names (both names of a move).
    pub touched: Vec<String>,
    pub tool_result: String,
    pub notice: String,
}

#[derive(Serialize)]
struct OpRef<'a> {
    op: &'a str,
    id: &'a str,
}

#[derive(Serialize)]
struct Interrupted<'a> {
    status: &'static str,
    results: &'a [OpRef<'a>],
    not_applied: &'a [OpRef<'a>],
    uncertain: &'a [OpRef<'a>],
    note: &'static str,
}

/// The notes `op` names: its note, or both names of a rename or move.
fn names(op: &Operation) -> Vec<String> {
    match op {
        Operation::Rename { from, to, .. } | Operation::Move { from, to, .. } => {
            vec![from.clone(), to.clone()]
        }
        other => vec![other.id().to_owned()],
    }
}

/// Whether `op` plainly never ran, in one consistent read: a create's name is still free, or
/// an edit's or delete's note still holds exactly the approved text. A note that cannot be
/// read proves nothing, and neither does a rename or move (its backlinks may be rewritten).
/// A note is present only under its exact id.
fn never_ran(store: &LocalNoteStore, op: &Operation) -> bool {
    if matches!(op, Operation::Rename { .. } | Operation::Move { .. }) {
        return false;
    }
    let ids = [op.id().to_owned()];
    let Ok(read) = store.read_consistent(&ids) else {
        return false;
    };
    let present = read.ids.contains(&ids[0]);
    match (op, &read.texts[0]) {
        (Operation::Create { .. }, Ok(None)) => !present,
        (Operation::Edit { before, .. } | Operation::Delete { before, .. }, Ok(Some(text))) => {
            present && text == before
        }
        _ => false,
    }
}

/// `landed`: how many operations, in apply order, the last saved snapshot recorded as landed
/// (None in a file saved without it). Blocking (reads the notes of the operation under way).
pub(crate) fn recover(
    store: &LocalNoteStore,
    proposal: &Proposal,
    landed: Option<u32>,
) -> Recovered {
    let ordered = apply_order(&proposal.ops);
    let mut outcomes = vec![RecoveredOutcome::Uncertain; proposal.ops.len()];
    if let Some(landed) = landed {
        let next = landed as usize;
        let under_way_never_ran = ordered.get(next).is_none_or(|(_, op)| never_ran(store, op));
        for (at, (index, _)) in ordered.iter().enumerate() {
            outcomes[*index] = match at.cmp(&next) {
                std::cmp::Ordering::Less => RecoveredOutcome::Applied,
                std::cmp::Ordering::Equal if !under_way_never_ran => RecoveredOutcome::Uncertain,
                _ => RecoveredOutcome::NotApplied,
            };
        }
    }
    let refs = |wanted: RecoveredOutcome| {
        ordered
            .iter()
            .filter(|(index, _)| outcomes[*index] == wanted)
            .map(|(_, op)| OpRef {
                op: op.name(),
                id: op.id(),
            })
            .collect::<Vec<_>>()
    };
    let (done, not_applied, uncertain) = (
        refs(RecoveredOutcome::Applied),
        refs(RecoveredOutcome::NotApplied),
        refs(RecoveredOutcome::Uncertain),
    );
    let list = |ops: &[OpRef]| {
        if ops.is_empty() {
            return "nothing".to_owned();
        }
        ops.iter()
            .map(|op| format!("{} {}", op.op, op.id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut notice = format!(
        "Applying proposal {} was cut off. Applied: {}.",
        proposal.id,
        list(&done)
    );
    if !not_applied.is_empty() {
        notice.push_str(&format!(" Not applied: {}.", list(&not_applied)));
    }
    if !uncertain.is_empty() {
        notice.push_str(&format!(
            " Could not tell whether these were applied: {}.",
            list(&uncertain)
        ));
    }
    notice.push_str(" Undo is not offered after a crash.");
    let tool_result = to_json(&Interrupted {
        status: if not_applied.is_empty() && uncertain.is_empty() {
            "applied"
        } else {
            "partially_applied"
        },
        results: &done,
        not_applied: &not_applied,
        uncertain: &uncertain,
        note: "Applying was cut off (the app closed). What was applied stays and cannot be \
               undone from here. Nothing more was applied.",
    });
    let operations = proposal
        .ops
        .iter()
        .zip(&outcomes)
        .map(|(op, outcome)| RecoveredOperation {
            op: op.name().to_owned(),
            id: op.id().to_owned(),
            outcome: *outcome,
        })
        .collect();
    let touched = proposal
        .ops
        .iter()
        .zip(&outcomes)
        .filter(|(_, outcome)| **outcome != RecoveredOutcome::NotApplied)
        .flat_map(|(op, _)| names(op))
        .collect();
    Recovered {
        operations,
        touched,
        tool_result,
        notice,
    }
}
