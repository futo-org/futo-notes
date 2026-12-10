//! A proposal whose apply was cut off (the app was killed or crashed): which operations landed,
//! read from the vault.
//! An operation landed when its note holds exactly the text the apply writes; it did not when
//! its note still holds exactly the approved text. Anything else changed since, and is left
//! alone like undo leaves a note that no longer matches.

use std::collections::BTreeSet;

use futo_notes_store::LocalNoteStore;
use serde::Serialize;

use super::apply::{apply_order, seen_updates};
use super::{to_json, Operation, Proposal, UndoRecord, UndoStep};

enum Found {
    Landed(UndoStep),
    NotLanded,
    Changed,
}

/// What the vault says about an interrupted apply.
pub(crate) struct Recovered {
    pub undo: UndoRecord,
    pub applied: u32,
    pub total: u32,
    /// Set unless every operation landed.
    pub failure: Option<String>,
    pub tool_result: String,
    pub notice: String,
    pub seen: Vec<(String, Option<String>)>,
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
    changed_since: &'a [OpRef<'a>],
    note: &'static str,
}

fn text(store: &LocalNoteStore, id: &str) -> Option<String> {
    store.read_existing(id).ok().flatten()
}

/// `ids`: the vault's note ids, exact case, so a case-only rename reads right on a
/// case-insensitive file system.
fn find(store: &LocalNoteStore, ids: &BTreeSet<String>, op: &Operation) -> Found {
    match op {
        Operation::Create { id, content } => match text(store, id) {
            None => Found::NotLanded,
            Some(now) if now == *content => Found::Landed(UndoStep::Created {
                id: id.clone(),
                after: now,
            }),
            Some(_) => Found::Changed,
        },
        Operation::Edit { id, before, after } => match text(store, id) {
            Some(now) if now == *after => Found::Landed(UndoStep::Edited {
                id: id.clone(),
                before: before.clone(),
                after: now,
            }),
            Some(now) if now == *before => Found::NotLanded,
            _ => Found::Changed,
        },
        Operation::Delete { id, before } => match text(store, id) {
            None => Found::Landed(UndoStep::Deleted {
                id: id.clone(),
                before: before.clone(),
            }),
            Some(now) if now == *before => Found::NotLanded,
            Some(_) => Found::Changed,
        },
        Operation::Rename { from, to } | Operation::Move { from, to } => {
            match (
                ids.contains(from),
                ids.contains(to).then(|| text(store, to)),
            ) {
                (false, Some(Some(after))) => Found::Landed(UndoStep::Renamed {
                    from: from.clone(),
                    to: to.clone(),
                    after,
                }),
                (true, None) => Found::NotLanded,
                _ => Found::Changed,
            }
        }
    }
}

/// None when nothing landed and every note is as approved: the proposal can wait for
/// approval again. Blocking (reads the proposal's notes).
pub(crate) fn recover(store: &LocalNoteStore, proposal: &Proposal) -> Option<Recovered> {
    let mut steps = Vec::new();
    let mut done = Vec::new();
    let mut not_applied = Vec::new();
    let mut changed = Vec::new();
    let renames = proposal
        .ops
        .iter()
        .any(|op| matches!(op, Operation::Rename { .. } | Operation::Move { .. }));
    let ids = if renames {
        store
            .snapshot()
            .notes
            .into_iter()
            .map(|note| note.id)
            .collect()
    } else {
        BTreeSet::new()
    };
    for (_, op) in apply_order(&proposal.ops) {
        let entry = OpRef {
            op: op.name(),
            id: op.id(),
        };
        match find(store, &ids, op) {
            Found::Landed(step) => {
                steps.push(step);
                done.push(entry);
            }
            Found::NotLanded => not_applied.push(entry),
            Found::Changed => changed.push(entry),
        }
    }
    if done.is_empty() && changed.is_empty() {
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
    if !changed.is_empty() {
        gaps.push(format!("Changed since, not undoable: {}.", list(&changed)));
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
        changed_since: &changed,
        note: "Applying was cut off (the app closed). What was applied stays; the user can \
               undo it. Nothing more was applied.",
    });
    let seen = steps.iter().flat_map(seen_updates).collect();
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
        seen,
    })
}
