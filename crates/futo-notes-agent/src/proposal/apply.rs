use futo_notes_model::{collision_key, split_id};
use futo_notes_store::{
    GuardedChange, GuardedResult, LocalNoteStore, MutationResult, OnRefusal, RelinkedNote,
};
use serde::Serialize;

use super::{to_json, Applied, Operation, Proposal, Relinked, UndoRecord, UndoStep, Undone};
use crate::tools::{SeenNote, SeenTexts};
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

#[derive(Serialize)]
struct StoppedResult<'a> {
    status: &'static str,
    results: &'a [OpRef<'a>],
    not_applied: &'a [OpRef<'a>],
    stopped: &'a str,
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
        Operation::Rename { from, to, before } | Operation::Move { from, to, before } => {
            GuardedChange::Rename {
                from,
                to,
                expected: before,
                relink: true,
            }
        }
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
        .unwrap_or_else(|reason| failed_all(changes, &reason))
}

fn failed_all(changes: &[GuardedChange], reason: &str) -> Vec<GuardedResult> {
    changes
        .iter()
        .map(|_| GuardedResult::Failed {
            reason: reason.to_owned(),
        })
        .collect()
}

/// The undo step for an applied operation; ids are the engine's final ids.
fn undo_step(
    op: &Operation,
    final_id: Option<String>,
    prior: Option<String>,
    after: String,
    relinked: Vec<RelinkedNote>,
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
        Operation::Rename { from, to, .. } | Operation::Move { from, to, .. } => {
            UndoStep::Renamed {
                from: from.clone(),
                to: final_id.unwrap_or_else(|| to.clone()),
                after,
                before: prior,
                relinked: relinked
                    .into_iter()
                    .map(|note| Relinked {
                        id: note.id,
                        before: note.before,
                        after: note.after,
                    })
                    .collect(),
            }
        }
    }
}

/// What the model knows of the notes after `steps` applied, in order. It wrote created
/// notes and edits whole, so those count as read when it had the whole note; a renamed
/// note keeps what was read of it under its new id. Anything else is forgotten, so the
/// next edit needs a fresh read. A relinked note keeps its old text: it no longer matches.
pub(crate) fn update_seen(seen: &mut SeenTexts, steps: &[UndoStep]) {
    for step in steps {
        match step {
            UndoStep::Created { id, after } => {
                seen.insert(id.clone(), SeenNote::whole(after.clone()));
            }
            UndoStep::Edited { id, before, after } => {
                match seen.remove(id) {
                    Some(note) if note.text == *before && note.is_whole() => {
                        seen.insert(id.clone(), SeenNote::whole(after.clone()));
                    }
                    _ => {}
                };
            }
            UndoStep::Deleted { id, .. } => {
                seen.remove(id);
            }
            UndoStep::Renamed {
                from,
                to,
                after,
                before,
                ..
            } => {
                let Some(note) = seen.remove(from) else {
                    continue;
                };
                if before.as_ref() != Some(&note.text) {
                    continue;
                }
                if note.text == *after {
                    seen.insert(to.clone(), note);
                } else if note.is_whole() {
                    seen.insert(to.clone(), SeenNote::whole(after.clone()));
                }
            }
        }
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

/// The undo step for an applied change of `op`: the facts the store read under its gate.
fn step_of(op: &Operation, result: &GuardedResult) -> Option<UndoStep> {
    let GuardedResult::Applied {
        mutation,
        prior,
        after,
        relinked,
    } = result
    else {
        return None;
    };
    Some(undo_step(
        op,
        mutation.final_id.clone(),
        prior.clone(),
        after.clone().unwrap_or_default(),
        relinked.clone(),
    ))
}

/// Where a rename or move put its note (the store's final id); None for other steps.
fn renamed_to(step: &UndoStep) -> Option<String> {
    match step {
        UndoStep::Renamed { to, .. } => Some(to.clone()),
        _ => None,
    }
}

/// Apply via `LocalNoteStore::apply_guarded_with`, in `apply_order`. `landed(count)` runs
/// after each operation lands, before the next starts, with how many have landed so far.
/// Err from it stops the apply there. Blocking.
pub(crate) fn apply(
    store: &LocalNoteStore,
    proposal: &Proposal,
    landed: &mut dyn FnMut(u32) -> Result<(), String>,
) -> Applied {
    let ordered = apply_order(&proposal.ops);
    let changes = ordered
        .iter()
        .map(|(_, op)| to_change(op))
        .collect::<Vec<_>>();
    // The apply stops at its first refusal, so the n-th applied change is the n-th operation.
    let mut steps: Vec<UndoStep> = Vec::new();
    let mut record = |result: &GuardedResult| {
        let op = ordered[steps.len()].1;
        steps.extend(step_of(op, result));
        landed(steps.len() as u32)
    };
    let (results, checkpoint) =
        match store.apply_guarded_with(&changes, OnRefusal::Stop, &mut record) {
            Ok(batch) => (batch.results, batch.checkpoint_failure),
            Err(reason) => (failed_all(&changes, &reason), None),
        };

    let mut mutations = Vec::new();
    let mut done = Vec::new();
    let mut failed: Option<(usize, &Operation, String)> = None;
    let mut not_applied = Vec::new();
    for ((index, op), result) in ordered.into_iter().zip(results) {
        match result {
            GuardedResult::Applied { mutation, .. } if failed.is_none() => {
                let final_id = renamed_to(&steps[done.len()]);
                mutations.push(mutation);
                done.push(OpRef {
                    op: op.name(),
                    id: op.id(),
                    final_id,
                });
            }
            GuardedResult::Refused { reason } | GuardedResult::Failed { reason }
                if failed.is_none() =>
            {
                failed = Some((index, op, reason));
            }
            _ => not_applied.push(OpRef {
                op: op.name(),
                id: op.id(),
                final_id: None,
            }),
        }
    }

    let total = proposal.ops.len() as u32;
    let applied = done.len() as u32;
    let (failure, tool_result) = match (&failed, &checkpoint) {
        (None, Some(reason)) => {
            let failure = format!(
                "the conversation could not be saved after {applied} of {total} operations, \
                 so applying stopped: {reason}"
            );
            let result = to_json(&StoppedResult {
                status: if applied == total {
                    "applied"
                } else {
                    "partially_applied"
                },
                results: &done,
                not_applied: &not_applied,
                stopped: &failure,
                note: "The applied changes stay; the user can undo them.",
            });
            (Some(failure), result)
        }
        (None, None) => (
            None,
            to_json(&FullResult {
                status: "applied",
                results: &done,
            }),
        ),
        (Some((index, op, reason)), _) => {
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
    }
}

/// The change that reverses a step. A rename goes back without rewriting any backlink:
/// the notes it relinked are put back exactly, one by one, by `restores`.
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
        UndoStep::Renamed {
            from, to, after, ..
        } => GuardedChange::Rename {
            from: to,
            to: from,
            expected: Some(after),
            relink: false,
        },
    }
}

/// After a rename went back: its own text (a link to itself), then each relinked note.
fn restores(step: &UndoStep) -> Vec<(String, GuardedChange)> {
    let UndoStep::Renamed {
        from,
        after,
        before,
        relinked,
        ..
    } = step
    else {
        return Vec::new();
    };
    let own = before
        .as_ref()
        .filter(|before| *before != after)
        .map(|before| (from.clone(), after.clone(), before.clone()));
    let others = relinked
        .iter()
        .map(|note| (note.id.clone(), note.after.clone(), note.before.clone()));
    own.into_iter()
        .chain(others)
        .map(|(id, expected, content)| {
            let change = GuardedChange::Replace {
                id: id.clone(),
                expected,
                content,
            };
            (id, change)
        })
        .collect()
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

fn refusal(result: GuardedResult) -> Result<MutationResult, String> {
    match result {
        GuardedResult::Applied { mutation, .. } => Ok(mutation),
        GuardedResult::Refused { reason } => Err(plain(&reason)),
        GuardedResult::Failed { reason } => Err(reason),
        GuardedResult::NotAttempted => Err("not attempted".to_owned()),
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

/// Whether `id` is a skipped note, compared as storage compares names (`collision_key`):
/// `work/B` and `Work/B` are one note on a case-insensitive disk.
fn is_skipped(skipped: &[SkippedNote], id: &str) -> bool {
    let key = collision_key(id);
    skipped.iter().any(|note| collision_key(&note.id) == key)
}

/// Marks each of `notes` not yet skipped as skipped, for `reason`.
fn hold(skipped: &mut Vec<SkippedNote>, notes: &[&str], reason: &str) {
    for id in notes {
        if !is_skipped(skipped, id) {
            skipped.push(SkippedNote {
                id: (*id).to_owned(),
                reason: reason.to_owned(),
            });
        }
    }
}

/// Every note a step touched: the one it wrote or moved (both names) and each it relinked.
fn touched(step: &UndoStep) -> Vec<&str> {
    let (now, restored) = ids(step);
    let mut notes = vec![now, restored];
    if let UndoStep::Renamed { relinked, .. } = step {
        notes.extend(relinked.iter().map(|note| note.id.as_str()));
    }
    notes
}

/// Blocking. Each step is reversed under its own guarded batch, last step first. A note
/// skipped once (changed since, or its links not restored) is left alone by every earlier
/// step too: its text may match an earlier state by chance, and it is no longer the agent's.
/// A step whose own reversal is refused holds back every note it touched the same way, so an
/// earlier step cannot undo a note the later one changed (a create's note it relinked).
pub(crate) fn undo(store: &LocalNoteStore, proposal_id: &str, record: &UndoRecord) -> Undone {
    let mut mutations = Vec::new();
    let mut undone_ids = Vec::new();
    let mut skipped: Vec<SkippedNote> = Vec::new();
    let mut forget = Vec::new();
    for step in record.steps.iter().rev() {
        let (now, restored) = ids(step);
        for id in [now, restored] {
            if !forget.iter().any(|known| known == id) {
                forget.push(id.to_owned());
            }
        }
        let notes = touched(step);
        if let Some(held) = notes.iter().find(|id| is_skipped(&skipped, id)) {
            let reason = format!("a later change to {held} could not be undone");
            hold(&mut skipped, &notes, &reason);
            continue;
        }
        let result = run(store, &[inverse(step)], OnRefusal::Stop).remove(0);
        match refusal(result) {
            Ok(mutation) => {
                mutations.push(mutation);
                undone_ids.push(restored.to_owned());
            }
            Err(reason) => {
                skipped.push(SkippedNote {
                    id: now.to_owned(),
                    reason,
                });
                hold(
                    &mut skipped,
                    &notes,
                    &format!("the undo of {now} was refused"),
                );
                continue;
            }
        }
        let restores: Vec<_> = restores(step)
            .into_iter()
            .filter(|(id, _)| !is_skipped(&skipped, id))
            .collect();
        let changes = restores
            .iter()
            .map(|(_, change)| change.clone())
            .collect::<Vec<_>>();
        for ((id, _), result) in restores.iter().zip(run(store, &changes, OnRefusal::Skip)) {
            match refusal(result) {
                Ok(mutation) => mutations.push(mutation),
                Err(reason) => skipped.push(SkippedNote {
                    id: id.clone(),
                    reason: format!("its links were not restored: {reason}"),
                }),
            }
        }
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
