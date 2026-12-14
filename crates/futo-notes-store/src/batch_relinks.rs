//! What a guarded batch's own renames rewrote, so a later change in the batch is checked
//! against it rather than refused for it.

use crate::guarded::{GuardedChange, GuardedResult};

/// Notes this batch's renames relinked: by id now, the text before the batch and the text
/// now. A later change that expects a relinked note's text from before the batch expects the
/// relinked text instead, so renaming two notes where one links the other lands both.
#[derive(Default)]
pub(crate) struct Rewritten(std::collections::HashMap<String, (String, String)>);

impl Rewritten {
    /// `change` with an `expected` text carried through this batch's relinks. Err (a refusal
    /// reason) when the note was relinked in this batch but its text before the batch was not
    /// the one expected: the relink may have produced the expected text by chance.
    pub(crate) fn carry(&self, change: &GuardedChange) -> Result<GuardedChange, String> {
        let carried = |id: &str, expected: String| match self.0.get(id) {
            None => Ok(expected),
            Some((before, now)) if *before == expected => Ok(now.clone()),
            Some(_) => Err(format!("{id} changed since it was read")),
        };
        Ok(match change.clone() {
            GuardedChange::Replace {
                id,
                expected,
                content,
            } => GuardedChange::Replace {
                expected: carried(&id, expected)?,
                id,
                content,
            },
            GuardedChange::Delete { id, expected } => GuardedChange::Delete {
                expected: carried(&id, expected)?,
                id,
            },
            GuardedChange::Rename {
                from,
                to,
                expected,
                relink,
            } => GuardedChange::Rename {
                expected: expected.map(|text| carried(&from, text)).transpose()?,
                from,
                to,
                relink,
            },
            create @ GuardedChange::Create { .. } => create,
        })
    }

    pub(crate) fn record(&mut self, change: &GuardedChange, result: &GuardedResult) {
        let GuardedResult::Applied {
            mutation, relinked, ..
        } = result
        else {
            return;
        };
        match change {
            GuardedChange::Rename { from, to, .. } => {
                // The note moved: what this batch did to it moves with it.
                if let Some(entry) = self.0.remove(from) {
                    let final_id = mutation.final_id.clone().unwrap_or_else(|| to.clone());
                    self.0.insert(final_id, entry);
                }
                for note in relinked {
                    let entry = self
                        .0
                        .entry(note.id.clone())
                        .or_insert_with(|| (note.before.clone(), note.before.clone()));
                    if entry.1 == note.before {
                        entry.1 = note.after.clone();
                    } else {
                        *entry = (note.before.clone(), note.after.clone());
                    }
                }
            }
            GuardedChange::Create { id, .. }
            | GuardedChange::Replace { id, .. }
            | GuardedChange::Delete { id, .. } => {
                self.0.remove(id);
            }
        }
    }
}
