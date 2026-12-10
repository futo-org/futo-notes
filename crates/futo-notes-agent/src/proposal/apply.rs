use futo_notes_model::split_id;
use futo_notes_store::{GuardedChange, GuardedResult, LocalNoteStore, OnRefusal};
use serde::Serialize;

use super::{to_json, Applied, Operation, Proposal, UndoRecord, UndoStep, Undone};
use crate::{SkippedNote, UndoReport};

#[derive(Serialize)]
struct OpRef<'a> {
    op: &'a str,
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    final_id: Option<String>,
}

#[derive(Serialize)]
struct FailedOp<'a> {
    index: usize,
    op: &'a str,
    id: &'a str,
    reason: &'a str,
}

#[derive(Serialize)]
struct FullResult<'a> {
    status: &'static str,
    results: &'a [OpRef<'a>],
}

#[derive(Serialize)]
struct PartialResult<'a> {
    status: &'static str,
    results: &'a [OpRef<'a>],
    failed: &'a FailedOp<'a>,
    not_applied: &'a [OpRef<'a>],
    note: &'static str,
}

fn to_change(op: &Operation) -> GuardedChange {
    match op.clone() {
        Operation::Create { id, content } => GuardedChange::Create { id, content },
        Operation::Edit { id, before, after } => GuardedChange::Replace {
            id,
            expected: before,
            content: after,
        },
        Operation::Delete { id, before } => GuardedChange::Delete {
            id,
            expected: before,
        },
        Operation::Rename { from, to } | Operation::Move { from, to } => GuardedChange::Rename {
            from,
            to,
            expected: None,
        },
    }
}

/// `apply_guarded`'s results, or one `Failed` per change when the gate cannot be taken.
fn run(
    store: &LocalNoteStore,
    changes: &[GuardedChange],
    on_refusal: OnRefusal,
) -> Vec<GuardedResult> {
    store
        .apply_guarded(changes, on_refusal)
        .unwrap_or_else(|reason| {
            changes
                .iter()
                .map(|_| GuardedResult::Failed {
                    reason: reason.clone(),
                })
                .collect()
        })
}

/// The undo step for an applied operation; ids are the engine's final ids.
fn undo_step(
    op: &Operation,
    final_id: Option<String>,
    prior: Option<String>,
    after: String,
) -> UndoStep {
    match op {
        Operation::Create { id, .. } => UndoStep::Created {
            id: final_id.unwrap_or_else(|| id.clone()),
            after,
        },
        Operation::Edit { id, before, .. } => UndoStep::Edited {
            id: id.clone(),
            before: prior.unwrap_or_else(|| before.clone()),
            after,
        },
        Operation::Delete { id, before } => UndoStep::Deleted {
            id: id.clone(),
            before: prior.unwrap_or_else(|| before.clone()),
        },
        Operation::Rename { from, to } | Operation::Move { from, to } => UndoStep::Renamed {
            from: from.clone(),
            to: final_id.unwrap_or_else(|| to.clone()),
            after,
        },
    }
}

/// What the agent has now seen of the notes an applied step touched (None = forget).
pub(super) fn seen_updates(step: &UndoStep) -> Vec<(String, Option<String>)> {
    match step.clone() {
        UndoStep::Created { id, after } | UndoStep::Edited { id, after, .. } => {
            vec![(id, Some(after))]
        }
        UndoStep::Deleted { id, .. } => vec![(id, None)],
        UndoStep::Renamed { from, to, after } => vec![(from, None), (to, Some(after))],
    }
}

/// The operations with their model indices, creates, edits and deletes first, then renames
/// and moves, each group in the model's order. A rename rewrites backlinks in other notes,
/// which would fail the exact-text guard of a later edit or delete of one of them. Undo runs
/// in reverse, so the reverse rename restores those links before the content steps are checked.
pub(super) fn apply_order(ops: &[Operation]) -> Vec<(usize, &Operation)> {
    let is_rename =
        |op: &&Operation| matches!(op, Operation::Rename { .. } | Operation::Move { .. });
    let (renames, content): (Vec<_>, Vec<_>) =
        ops.iter().enumerate().partition(|(_, op)| is_rename(op));
    content.into_iter().chain(renames).collect()
}

/// Apply via `LocalNoteStore::apply_guarded`, in `apply_order`. Blocking.
pub(crate) fn apply(store: &LocalNoteStore, proposal: &Proposal) -> Applied {
    let ordered = apply_order(&proposal.ops);
    let changes = ordered
        .iter()
        .map(|(_, op)| to_change(op))
        .collect::<Vec<_>>();
    let results = run(store, &changes, OnRefusal::Stop);

    let mut mutations = Vec::new();
    let mut steps = Vec::new();
    let mut seen = Vec::new();
    let mut done = Vec::new();
    let mut failed: Option<(usize, &Operation, String)> = None;
    let mut not_applied = Vec::new();
    for ((index, op), result) in ordered.into_iter().zip(results) {
        let (mutation, prior, after) = match result {
            GuardedResult::Applied {
                mutation,
                prior,
                after,
            } if failed.is_none() => (mutation, prior, after),
            GuardedResult::Refused { reason } | GuardedResult::Failed { reason }
                if failed.is_none() =>
            {
                failed = Some((index, op, reason));
                continue;
            }
            _ => {
                not_applied.push(OpRef {
                    op: op.name(),
                    id: op.id(),
                    final_id: None,
                });
                continue;
            }
        };
        let step = undo_step(
            op,
            mutation.final_id.clone(),
            prior,
            after.unwrap_or_default(),
        );
        mutations.push(mutation);
        let reported_final = match &step {
            UndoStep::Renamed { to, .. } => Some(to.clone()),
            _ => None,
        };
        seen.extend(seen_updates(&step));
        steps.push(step);
        done.push(OpRef {
            op: op.name(),
            id: op.id(),
            final_id: reported_final,
        });
    }

    let total = proposal.ops.len() as u32;
    let applied = done.len() as u32;
    let (failure, tool_result) = match &failed {
        None => (
            None,
            to_json(&FullResult {
                status: "applied",
                results: &done,
            }),
        ),
        Some((index, op, reason)) => {
            let number = index + 1;
            let failure = format!("operation {number} ({} {}): {reason}", op.name(), op.id());
            let result = to_json(&PartialResult {
                status: "partially_applied",
                results: &done,
                failed: &FailedOp {
                    index: number,
                    op: op.name(),
                    id: op.id(),
                    reason,
                },
                not_applied: &not_applied,
                note: "The applied changes stay; the user can undo them.",
            });
            (Some(failure), result)
        }
    };
    Applied {
        mutations,
        undo: UndoRecord {
            summary: proposal.summary.clone(),
            steps,
        },
        applied,
        total,
        failure,
        tool_result,
        seen,
    }
}

fn inverse(step: &UndoStep) -> GuardedChange {
    match step.clone() {
        UndoStep::Created { id, after } => GuardedChange::Delete {
            id,
            expected: after,
        },
        UndoStep::Edited { id, before, after } => GuardedChange::Replace {
            id,
            expected: after,
            content: before,
        },
        UndoStep::Deleted { id, before } => GuardedChange::Create {
            id,
            content: before,
        },
        UndoStep::Renamed { from, to, after } => GuardedChange::Rename {
            from: to,
            to: from,
            expected: Some(after),
        },
    }
}

/// The id the note has now (before undo), and the id it has once undone.
fn ids(step: &UndoStep) -> (&str, &str) {
    match step {
        UndoStep::Created { id, .. }
        | UndoStep::Edited { id, .. }
        | UndoStep::Deleted { id, .. } => (id, id),
        UndoStep::Renamed { from, to, .. } => (to, from),
    }
}

/// A refusal from `apply_guarded` in the words the user sees.
fn plain(reason: &str) -> String {
    if reason.ends_with("changed since it was read") {
        "changed since the agent wrote it".to_owned()
    } else if reason.ends_with("no longer exists") {
        "it no longer exists".to_owned()
    } else if reason.ends_with("is open in the editor") {
        "it is open in the editor".to_owned()
    } else if reason.ends_with(" is taken") || reason.starts_with("a note named ") {
        "its old name is taken".to_owned()
    } else {
        reason.to_owned()
    }
}

/// Blocking.
pub(crate) fn undo(store: &LocalNoteStore, proposal_id: &str, record: &UndoRecord) -> Undone {
    let steps = record.steps.iter().rev().collect::<Vec<_>>();
    let inverses = steps.iter().map(|step| inverse(step)).collect::<Vec<_>>();
    let results = run(store, &inverses, OnRefusal::Skip);

    let mut mutations = Vec::new();
    let mut undone_ids = Vec::new();
    let mut skipped = Vec::new();
    let mut forget = Vec::new();
    for (step, result) in steps.iter().zip(results) {
        let (now, restored) = ids(step);
        for id in [now, restored] {
            if !forget.iter().any(|known| known == id) {
                forget.push(id.to_owned());
            }
        }
        let reason = match result {
            GuardedResult::Applied { mutation, .. } => {
                mutations.push(mutation);
                undone_ids.push(restored.to_owned());
                continue;
            }
            GuardedResult::Refused { reason } => plain(&reason),
            GuardedResult::Failed { reason } => reason,
            GuardedResult::NotAttempted => "not attempted".to_owned(),
        };
        skipped.push(SkippedNote {
            id: now.to_owned(),
            reason,
        });
    }

    let list = |ids: &[String]| {
        if ids.is_empty() {
            "nothing".to_owned()
        } else {
            ids.join(", ")
        }
    };
    let mut model_note = format!(
        "(Automatic note: the user undid proposal {proposal_id} \"{}\". Undone: {}.",
        record.summary,
        list(&undone_ids)
    );
    if !skipped.is_empty() {
        let skipped_list = skipped
            .iter()
            .map(|note| format!("{} ({})", note.id, note.reason))
            .collect::<Vec<_>>();
        model_note.push_str(&format!(" Skipped: {}.", skipped_list.join(", ")));
    }
    model_note.push(')');

    Undone {
        report: UndoReport {
            proposal_id: proposal_id.to_owned(),
            mutations,
            undone: undone_ids.iter().map(|id| split_id(id).1).collect(),
            skipped,
        },
        model_note,
        forget,
    }
}
