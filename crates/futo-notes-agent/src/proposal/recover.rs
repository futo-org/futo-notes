//! A proposal whose apply was cut off (the app was killed or crashed): which operations landed,
//! read from the vault in one consistent read.
//!
//! An operation landed when its notes hold exactly the text the apply writes, and did not when
//! they still hold exactly the approved text. Anything else changed since, and is left alone
//! like undo leaves a note that no longer matches. A note that cannot be read proves nothing.
//!
//! The snapshot says how many operations, in apply order, had landed (`landed`): those landed,
//! the next one may have, and the rest were never attempted. The notes still decide the one
//! that may have, but a missing note for a delete or a matching note for a create proves
//! nothing (somebody else may have deleted or made it): it is Uncertain and gets no undo.
//! A snapshot from before `landed` was kept has only the notes: the apply stops at its first
//! refusal, so an operation that looks landed after one that plainly did not land is somebody
//! else's doing, and a delete or create counts as landed only when a later operation did.

use std::collections::{BTreeMap, BTreeSet};

use futo_notes_model::rewrite_wikilinks;
use futo_notes_store::LocalNoteStore;
use serde::Serialize;

use super::apply::apply_order;
use super::{to_json, Operation, Proposal, Relinked, UndoRecord, UndoStep};

enum Found {
    Landed(UndoStep),
    NotLanded,
    Changed,
    /// Its notes could not be read, or it looked landed out of order: no undo.
    Uncertain,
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
    uncertain: &'a [OpRef<'a>],
    note: &'static str,
}

/// The vault as one read: every id, and the text of each note the proposal names.
struct Vault {
    ids: BTreeSet<String>,
    texts: BTreeMap<String, Result<Option<String>, String>>,
}

impl Vault {
    fn read(store: &LocalNoteStore, proposal: &Proposal) -> Result<Self, String> {
        let mut wanted = Vec::new();
        for op in &proposal.ops {
            match op {
                Operation::Rename { from, to, .. } | Operation::Move { from, to, .. } => {
                    wanted.extend([from.clone(), to.clone()]);
                }
                other => wanted.push(other.id().to_owned()),
            }
        }
        let read = store.read_consistent(&wanted)?;
        Ok(Self {
            ids: read.ids.into_iter().collect(),
            texts: wanted.into_iter().zip(read.texts).collect(),
        })
    }

    /// Ok(None) when the note is missing; Err when it cannot be read. A note is present only
    /// under its exact id, so a case-only rename reads right on a case-insensitive disk.
    fn text(&self, id: &str) -> Result<Option<String>, ()> {
        let read = self.texts.get(id);
        if !self.ids.contains(id) {
            return match read {
                Some(Err(_)) => Err(()),
                _ => Ok(None),
            };
        }
        match read {
            Some(Ok(Some(text))) => Ok(Some(text.clone())),
            _ => Err(()),
        }
    }
}

/// The landed renames in apply order, and the vault's ids as the first of them found it.
struct Renames {
    landed: Vec<(String, String)>,
    ids_before: Vec<String>,
}

impl Renames {
    /// `text` (note `id`'s) as the landed renames rewrote it, one rename at a time as the
    /// engine does, and each rename's change to it by its index in `landed`.
    fn rewrite(&self, text: &str, id: &str) -> (String, Vec<(usize, Relinked)>) {
        let mut ids = self.ids_before.clone();
        let mut text = text.to_owned();
        let mut changes = Vec::new();
        for (index, (old, new)) in self.landed.iter().enumerate() {
            let (next, count) = rewrite_wikilinks(&text, old, new, &ids);
            if count > 0 && next != text {
                changes.push((
                    index,
                    Relinked {
                        id: id.to_owned(),
                        before: text.clone(),
                        after: next.clone(),
                    },
                ));
                text = next;
            }
            if let Some(at) = ids.iter().position(|known| known == old) {
                ids[at] = new.clone();
            }
        }
        (text, changes)
    }
}

/// What one rename's notes may hold, and which landed rename rewrote it at each step.
struct RenameTexts {
    /// Its text when the rename ran: `before` as the renames landed before it rewrote it.
    pre: String,
    /// Those earlier renames' rewrites, by index in `Renames::landed`, under its old id.
    earlier: Vec<(usize, Relinked)>,
    /// Its text at its new id as each later rename in the proposal may have left it: the
    /// first is its own move's (a link to itself rewritten), then one more later rename each.
    /// With each, the later renames' rewrites by their position after this one.
    after: Vec<(String, Vec<(usize, Relinked)>)>,
}

fn rename_texts(
    renames: &Renames,
    before: &str,
    from: &str,
    to: &str,
    later: &[(String, String)],
) -> RenameTexts {
    let (pre, earlier) = renames.rewrite(before, from);
    let own_at = renames.landed.len();
    let after = (0..=later.len())
        .map(|count| {
            let mut chain = Renames {
                landed: renames.landed.clone(),
                ids_before: renames.ids_before.clone(),
            };
            chain.landed.push((from.to_owned(), to.to_owned()));
            chain.landed.extend(later[..count].iter().cloned());
            let (text, changes) = chain.rewrite(before, to);
            let by_later = changes
                .into_iter()
                .filter(|(index, _)| *index > own_at)
                .map(|(index, change)| (index - own_at - 1, change))
                .collect();
            (text, by_later)
        })
        .collect();
    RenameTexts {
        pre,
        earlier,
        after,
    }
}

/// A rename's verdict from its two notes, and the rewrites of it to hand to other renames
/// (by index in `Renames::landed`, and by position among the later renames).
fn find_rename(
    vault: &Vault,
    from: &str,
    to: &str,
    before: Option<&String>,
    texts: Option<RenameTexts>,
) -> (Found, Vec<(usize, Relinked)>, Vec<(usize, Relinked)>) {
    let none = (Vec::new(), Vec::new());
    let (Ok(source), Ok(destination)) = (vault.text(from), vault.text(to)) else {
        return (Found::Uncertain, none.0, none.1);
    };
    let (Some(before), Some(texts)) = (before, texts) else {
        // Saved before the source text was kept: whose note sits at `to` cannot be told.
        let verdict = match (source, destination) {
            (None, Some(_)) => Found::Uncertain,
            _ => Found::Changed,
        };
        return (verdict, none.0, none.1);
    };
    match (source, destination) {
        (Some(now), None) if now == *before => (Found::NotLanded, none.0, none.1),
        (Some(now), None) if now == texts.pre => (Found::NotLanded, texts.earlier, none.1),
        (None, Some(now)) => {
            let Some((_, later)) = texts.after.iter().find(|(text, _)| *text == now) else {
                return (Found::Changed, none.0, none.1);
            };
            let step = UndoStep::Renamed {
                from: from.to_owned(),
                to: to.to_owned(),
                after: texts.after[0].0.clone(),
                before: Some(texts.pre.clone()),
                relinked: Vec::new(),
            };
            (Found::Landed(step), texts.earlier, later.clone())
        }
        _ => (Found::Changed, none.0, none.1),
    }
}

/// None when nothing landed and every note is as approved: the proposal can wait for
/// approval again. Blocking (reads the proposal's notes).
pub(crate) fn recover(
    store: &LocalNoteStore,
    proposal: &Proposal,
    landed: Option<usize>,
) -> Option<Recovered> {
    let ordered = apply_order(&proposal.ops);
    let found = match Vault::read(store, proposal) {
        Ok(vault) => settle(find_all(&vault, &ordered, landed), &ordered, landed),
        Err(_) => ordered
            .iter()
            .enumerate()
            .map(|(at, _)| match landed {
                Some(landed) if at > landed => Found::NotLanded,
                _ => Found::Uncertain,
            })
            .collect(),
    };

    let mut steps = Vec::new();
    let (mut done, mut not_applied, mut changed, mut uncertain) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
            Found::Changed => changed.push(entry),
            Found::Uncertain => uncertain.push(entry),
        }
    }
    if done.is_empty() && changed.is_empty() && uncertain.is_empty() {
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
    let mut notice = format!(
        "Applying proposal {} was cut off. Applied: {applied_list}. {gaps}",
        proposal.id
    )
    .trim_end()
    .to_owned();
    if steps
        .iter()
        .any(|step| matches!(step, UndoStep::Renamed { .. }))
    {
        notice.push_str(" Undo leaves links to a renamed note in other notes as they are.");
    }
    let tool_result = to_json(&Interrupted {
        status: if failure.is_none() {
            "applied"
        } else {
            "partially_applied"
        },
        results: &done,
        not_applied: &not_applied,
        changed_since: &changed,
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

/// Every operation's verdict, in apply order. The renames (last in that order) are read
/// first: a landed rename rewrote links in the notes the content operations wrote.
fn find_all(vault: &Vault, ordered: &[(usize, &Operation)], landed: Option<usize>) -> Vec<Found> {
    let mut found: Vec<Option<Found>> = ordered.iter().map(|_| None).collect();
    let rename_ops: Vec<(usize, &str, &str, Option<&String>)> = ordered
        .iter()
        .enumerate()
        .filter_map(|(at, (_, op))| match op {
            Operation::Rename { from, to, before } | Operation::Move { from, to, before } => {
                Some((at, from.as_str(), to.as_str(), before.as_ref()))
            }
            _ => None,
        })
        .collect();
    // The ids before the renames: each moved note back at its source.
    let mut renames = Renames {
        landed: Vec::new(),
        ids_before: vault.ids.iter().cloned().collect(),
    };
    for &(_, from, to, _) in rename_ops.iter().rev() {
        if !vault.ids.contains(from) {
            if let Some(at) = renames.ids_before.iter().position(|id| id == to) {
                renames.ids_before[at] = from.to_owned();
            }
        }
    }
    let mut landed_at = Vec::new();
    let mut relinks: Vec<Vec<Relinked>> = Vec::new();
    // Rewrites of earlier renamed notes by a later rename, by that rename's position.
    let mut deferred: Vec<Vec<Relinked>> = rename_ops.iter().map(|_| Vec::new()).collect();
    for (position, &(at, from, to, before)) in rename_ops.iter().enumerate() {
        let later: Vec<(String, String)> = rename_ops[position + 1..]
            .iter()
            .map(|&(_, from, to, _)| (from.to_owned(), to.to_owned()))
            .collect();
        let texts = before.map(|before| rename_texts(&renames, before, from, to, &later));
        let (verdict, earlier, by_later) = match landed {
            // Never attempted: whatever is at `to` is not the apply's.
            Some(landed) if at > landed => (Found::NotLanded, Vec::new(), Vec::new()),
            _ => find_rename(vault, from, to, before, texts),
        };
        for (index, change) in earlier {
            relinks[index].push(change);
        }
        for (offset, change) in by_later {
            deferred[position + 1 + offset].push(change);
        }
        if matches!(verdict, Found::Landed(_)) {
            renames.landed.push((from.to_owned(), to.to_owned()));
            landed_at.push(at);
            relinks.push(std::mem::take(&mut deferred[position]));
        }
        found[at] = Some(verdict);
    }

    for (at, (_, op)) in ordered.iter().enumerate() {
        let verdict = match op {
            Operation::Create { id, content } => match vault.text(id) {
                Err(()) => Found::Uncertain,
                Ok(None) => Found::NotLanded,
                Ok(Some(now)) => {
                    let (expected, changes) = renames.rewrite(content, id);
                    if now == expected {
                        collect(&mut relinks, changes);
                        Found::Landed(UndoStep::Created {
                            id: id.clone(),
                            after: content.clone(),
                        })
                    } else {
                        Found::Changed
                    }
                }
            },
            Operation::Edit { id, before, after } => match vault.text(id) {
                Err(()) => Found::Uncertain,
                Ok(Some(now)) => {
                    let (expected, changes) = renames.rewrite(after, id);
                    if now == expected {
                        collect(&mut relinks, changes);
                        Found::Landed(UndoStep::Edited {
                            id: id.clone(),
                            before: before.clone(),
                            after: after.clone(),
                        })
                    } else if now == *before {
                        Found::NotLanded
                    } else {
                        Found::Changed
                    }
                }
                Ok(None) => Found::Changed,
            },
            Operation::Delete { id, before } => match vault.text(id) {
                Err(()) => Found::Uncertain,
                Ok(None) => Found::Landed(UndoStep::Deleted {
                    id: id.clone(),
                    before: before.clone(),
                }),
                Ok(Some(now)) if now == *before => Found::NotLanded,
                Ok(Some(_)) => Found::Changed,
            },
            Operation::Rename { .. } | Operation::Move { .. } => continue,
        };
        found[at] = Some(verdict);
    }
    for (rename, notes) in landed_at.iter().zip(relinks) {
        if let Some(Found::Landed(UndoStep::Renamed { relinked, .. })) = &mut found[*rename] {
            *relinked = notes;
        }
    }
    found
        .into_iter()
        .map(|verdict| verdict.unwrap_or(Found::Uncertain))
        .collect()
}

/// Hands each rename's rewrite of a note to that rename.
fn collect(relinks: &mut [Vec<Relinked>], changes: Vec<(usize, Relinked)>) {
    for (rename, change) in changes {
        relinks[rename].push(change);
    }
}

/// A delete found missing or a create found in place: somebody else could have done it.
fn weak(op: &Operation) -> bool {
    matches!(op, Operation::Delete { .. } | Operation::Create { .. })
}

/// The notes' verdicts, settled by what the snapshot says had landed (see the module doc).
fn settle(found: Vec<Found>, ordered: &[(usize, &Operation)], landed: Option<usize>) -> Vec<Found> {
    let Some(landed) = landed else {
        return in_order(found, ordered);
    };
    found
        .into_iter()
        .zip(ordered)
        .enumerate()
        .map(|(at, (verdict, (_, op)))| match verdict {
            // It landed and its note was put back since.
            Found::NotLanded if at < landed => Found::Changed,
            Found::Landed(_) if at == landed && weak(op) => Found::Uncertain,
            _ if at > landed => Found::NotLanded,
            other => other,
        })
        .collect()
}

/// Without a recorded count. The apply stops at its first refusal, so an operation after one
/// that plainly did not land was never attempted: if it looks landed, the note is not the
/// apply's. A delete or create looks landed by itself only when a later operation proves
/// the apply got past it.
fn in_order(found: Vec<Found>, ordered: &[(usize, &Operation)]) -> Vec<Found> {
    let mut gap = false;
    let found: Vec<Found> = found
        .into_iter()
        .map(|verdict| match verdict {
            Found::NotLanded => {
                gap = true;
                Found::NotLanded
            }
            Found::Landed(_) if gap => Found::Uncertain,
            other => other,
        })
        .collect();
    let proven = found
        .iter()
        .zip(ordered)
        .rposition(|(verdict, (_, op))| matches!(verdict, Found::Landed(_)) && !weak(op));
    found
        .into_iter()
        .zip(ordered)
        .enumerate()
        .map(|(at, (verdict, (_, op)))| match verdict {
            Found::Landed(_) if weak(op) && proven.is_none_or(|proven| at > proven) => {
                Found::Uncertain
            }
            other => other,
        })
        .collect()
}
