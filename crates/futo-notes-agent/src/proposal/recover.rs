//! A proposal whose apply was cut off (the app was killed or crashed): which operations landed.
//!
//! Nothing is inferred from the notes. After each operation lands, the apply saves the undo
//! step of every operation landed so far: what each wrote, exactly, as the store read it under
//! its gate. Those operations are applied, with those steps. The one that was under way is
//! not applied only if its notes plainly show it never ran (each note it would change is still
//! as approved, a create's or a move's destination still free); otherwise nobody can tell, so
//! it gets no undo. The rest were never attempted. A file saved before the steps were kept
//! tells nothing: every operation is "could not tell", with no undo.
//!
//! Undo itself changes a note only while it holds exactly the text its step recorded, so a
//! note changed since the apply is skipped and reported, after a crash as in the live path.

use futo_notes_store::LocalNoteStore;
use serde::Serialize;

use super::apply::apply_order;
use super::{to_json, Operation, Proposal, UndoRecord, UndoStep};

enum Found {
    Landed(UndoStep),
    NotLanded,
    /// It may have landed: no undo.
    Uncertain,
}

/// What the saved progress says about an interrupted apply.
pub(crate) struct Recovered {
    pub undo: UndoRecord,
    pub applied: u32,
    pub total: u32,
    /// Set unless every operation landed.
    pub failure: Option<String>,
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

/// Whether `op`'s notes plainly show it never ran, in one consistent read. A note that cannot
/// be read proves nothing. A note is present only under its exact id, so a case-only rename
/// reads right on a case-insensitive disk.
fn never_ran(store: &LocalNoteStore, op: &Operation) -> bool {
    let ids = match op {
        Operation::Rename { from, to, .. } | Operation::Move { from, to, .. } => {
            vec![from.clone(), to.clone()]
        }
        other => vec![other.id().to_owned()],
    };
    let Ok(read) = store.read_consistent(&ids) else {
        return false;
    };
    let text = |at: usize| match &read.texts[at] {
        Ok(Some(text)) if read.ids.contains(&ids[at]) => Some(text.as_str()),
        _ => None,
    };
    let free = |at: usize| !read.ids.contains(&ids[at]) && matches!(read.texts[at], Ok(None));
    match op {
        Operation::Create { .. } => free(0),
        Operation::Edit { before, .. } | Operation::Delete { before, .. } => {
            text(0) == Some(before.as_str())
        }
        Operation::Rename { .. } | Operation::Move { .. } => text(0).is_some() && free(1),
    }
}

/// None when nothing landed and the operation under way never ran: the proposal can wait for
/// approval again. `landed`: the steps the last saved snapshot recorded (None in an older
/// file). Blocking (reads the notes of the operation under way).
pub(crate) fn recover(
    store: &LocalNoteStore,
    proposal: &Proposal,
    landed: Option<Vec<UndoStep>>,
) -> Option<Recovered> {
    let ordered = apply_order(&proposal.ops);
    let found: Vec<Found> = match landed {
        None => ordered.iter().map(|_| Found::Uncertain).collect(),
        Some(landed) => {
            let next = landed.len();
            let under_way = ordered
                .get(next)
                .map(|(_, op)| never_ran(store, op))
                .unwrap_or(true);
            let mut landed = landed.into_iter();
            (0..ordered.len())
                .map(|at| match at.cmp(&next) {
                    std::cmp::Ordering::Less => {
                        landed.next().map_or(Found::Uncertain, Found::Landed)
                    }
                    std::cmp::Ordering::Equal if under_way => Found::NotLanded,
                    std::cmp::Ordering::Equal => Found::Uncertain,
                    std::cmp::Ordering::Greater => Found::NotLanded,
                })
                .collect()
        }
    };

    let mut steps = Vec::new();
    let (mut done, mut not_applied, mut uncertain) = (Vec::new(), Vec::new(), Vec::new());
    for ((_, op), found) in ordered.iter().zip(found) {
        let entry = OpRef {
            op: op.name(),
            id: op.id(),
        };
        match found {
            Found::Landed(step) => {
                steps.push(step);
                done.push(entry);
            }
            Found::NotLanded => not_applied.push(entry),
            Found::Uncertain => uncertain.push(entry),
        }
    }
    if done.is_empty() && uncertain.is_empty() {
        return None;
    }
    let list = |ops: &[OpRef]| {
        ops.iter()
            .map(|op| format!("{} {}", op.op, op.id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut gaps = Vec::new();
    if !not_applied.is_empty() {
        gaps.push(format!("Not applied: {}.", list(&not_applied)));
    }
    if !uncertain.is_empty() {
        gaps.push(format!(
            "Could not tell whether these were applied, not undoable: {}.",
            list(&uncertain)
        ));
    }
    let gaps = gaps.join(" ");
    let failure = (!gaps.is_empty()).then(|| format!("applying was cut off. {gaps}"));
    let applied_list = if done.is_empty() {
        "nothing".to_owned()
    } else {
        list(&done)
    };
    let notice = format!(
        "Applying proposal {} was cut off. Applied: {applied_list}. {gaps}",
        proposal.id
    )
    .trim_end()
    .to_owned();
    let tool_result = to_json(&Interrupted {
        status: if failure.is_none() {
            "applied"
        } else {
            "partially_applied"
        },
        results: &done,
        not_applied: &not_applied,
        uncertain: &uncertain,
        note: "Applying was cut off (the app closed). What was applied stays; the user can \
               undo it. Nothing more was applied.",
    });
    Some(Recovered {
        applied: done.len() as u32,
        total: proposal.ops.len() as u32,
        undo: UndoRecord {
            summary: proposal.summary.clone(),
            steps,
        },
        failure,
        tool_result,
        notice,
    })
}
