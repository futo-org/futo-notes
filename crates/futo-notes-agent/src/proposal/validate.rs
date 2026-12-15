use std::collections::HashSet;

use futo_notes_model::{
    collision_key, make_id, resolve_wikilink, sanitize_title, split_id, validate_title,
    FilenameIssueKind, MAX_TITLE_LENGTH,
};
use futo_notes_store::{moved_note_id, LocalNoteStore};
use serde_json::{Map, Value};

use super::{Operation, Proposal};
use crate::tools::SeenTexts;

/// Parse propose_changes arguments and apply the validation rules. Blocking.
pub(crate) fn validate(
    store: &LocalNoteStore,
    arguments: &str,
    seen: &SeenTexts,
    id: String,
) -> Result<Proposal, Vec<String>> {
    let value: Value = serde_json::from_str(arguments)
        .map_err(|error| vec![format!("arguments are not valid JSON: {error}")])?;
    let Some(args) = value.as_object() else {
        return Err(vec!["arguments must be a JSON object".to_owned()]);
    };
    let mut errors = Vec::new();
    let summary = match args.get("summary").and_then(Value::as_str) {
        Some(summary) => summary.to_owned(),
        None => {
            errors.push("summary must be a string".to_owned());
            String::new()
        }
    };
    let raw_ops = match args.get("operations").and_then(Value::as_array) {
        Some(ops) if !ops.is_empty() && ops.len() <= 100 => ops,
        _ => {
            errors.push("operations must be an array of 1 to 100 operations".to_owned());
            return Err(errors);
        }
    };

    let mut checker = Checker {
        store,
        seen,
        all_ids: None,
    };
    let mut claimed = HashSet::new();
    let mut ops = Vec::new();
    for (index, raw) in raw_ops.iter().enumerate() {
        let empty = Map::new();
        let raw = raw.as_object().unwrap_or(&empty);
        let op = text(raw, "op").unwrap_or("");
        let named = text(raw, "id").or_else(|| text(raw, "title")).unwrap_or("");
        let prefix = format!("operation {} ({op} {named})", index + 1);
        match checker.operation(op, raw) {
            Ok(operation) => {
                let keys = touched(&operation)
                    .into_iter()
                    .map(collision_key)
                    .collect::<HashSet<_>>();
                if keys.iter().any(|key| claimed.contains(key)) {
                    errors.push(format!(
                        "{prefix}: this note is already in another operation; each note may appear in only one operation"
                    ));
                }
                claimed.extend(keys);
                ops.push(operation);
            }
            Err(error) => errors.push(format!("{prefix}: {error}")),
        }
    }
    if errors.is_empty() {
        Ok(Proposal { id, summary, ops })
    } else {
        Err(errors)
    }
}

/// Source and target ids of an operation, for the one-operation-per-note rule.
fn touched(op: &Operation) -> Vec<&str> {
    match op {
        Operation::Create { id, .. }
        | Operation::Edit { id, .. }
        | Operation::Delete { id, .. } => {
            vec![id]
        }
        Operation::Rename { from, to, .. } | Operation::Move { from, to, .. } => vec![from, to],
    }
}

fn text<'a>(raw: &'a Map<String, Value>, field: &str) -> Option<&'a str> {
    raw.get(field).and_then(Value::as_str)
}

fn need<'a>(raw: &'a Map<String, Value>, field: &str, op: &str) -> Result<&'a str, String> {
    text(raw, field).ok_or_else(|| format!("{op} needs a string \"{field}\""))
}

fn place(folder: &str) -> &str {
    if folder.is_empty() {
        "the top level"
    } else {
        folder
    }
}

/// The create title rules: something left after sanitizing, and at most 200 characters.
fn check_title(title: &str) -> Result<(), String> {
    let issues = validate_title(title);
    if issues
        .iter()
        .any(|issue| issue.kind == FilenameIssueKind::Empty)
        || sanitize_title(title).trim().is_empty()
    {
        return Err("the title is empty".to_owned());
    }
    if issues
        .iter()
        .any(|issue| issue.kind == FilenameIssueKind::TooLong)
    {
        return Err(format!(
            "the title is longer than {MAX_TITLE_LENGTH} characters"
        ));
    }
    Ok(())
}

/// Occurrences of `find` in `text`, overlapping ones included.
fn occurrences(text: &str, find: &str) -> usize {
    let mut count = 0;
    let mut start = 0;
    while let Some(found) = text[start..].find(find) {
        count += 1;
        let at = start + found;
        start = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    count
}

struct Checker<'a> {
    store: &'a LocalNoteStore,
    seen: &'a SeenTexts,
    all_ids: Option<Vec<String>>,
}

impl Checker<'_> {
    fn operation(&mut self, op: &str, raw: &Map<String, Value>) -> Result<Operation, String> {
        match op {
            "create" => self.create(raw),
            "edit" => self.edit(raw),
            "delete" => {
                let (id, before) = self.existing(need(raw, "id", op)?)?;
                Ok(Operation::Delete { id, before })
            }
            "rename" => self.rename(raw),
            "move" => self.move_note(raw),
            other => Err(format!(
                "unknown op \"{other}\"; use create, edit, delete, rename or move"
            )),
        }
    }

    /// An existing note's real id and current text; a wikilink-style id is resolved. The id
    /// must match a listed note exactly: a case-insensitive disk would read "dup" as "Dup".
    fn existing(&mut self, id: &str) -> Result<(String, String), String> {
        let all_ids = match &self.all_ids {
            Some(ids) => ids,
            None => self.all_ids.insert(
                self.store
                    .snapshot()?
                    .notes
                    .into_iter()
                    .map(|note| note.id)
                    .collect(),
            ),
        };
        if let Some(resolved) = resolve_wikilink(id, all_ids) {
            if let Ok(Some(current)) = self.store.read_existing(&resolved) {
                return Ok((resolved, current));
            }
        }
        Err(format!("no note with id {id}"))
    }

    fn id_free(&self, id: &str, exclude: Option<&str>) -> Result<(), String> {
        if self.store.note_id_free(id, exclude)? {
            return Ok(());
        }
        let (folder, title) = split_id(id);
        Err(format!(
            "a note named {title} already exists in {}; edit it or choose another title",
            place(&folder)
        ))
    }

    fn create(&mut self, raw: &Map<String, Value>) -> Result<Operation, String> {
        let title = need(raw, "title", "create")?;
        let folder = text(raw, "folder").unwrap_or("");
        let content = text(raw, "content").unwrap_or("");
        check_title(title)?;
        self.store.check_note_folder(folder)?;
        let id = make_id(folder, title);
        self.id_free(&id, None)?;
        Ok(Operation::Create {
            id,
            content: content.to_owned(),
        })
    }

    fn edit(&mut self, raw: &Map<String, Value>) -> Result<Operation, String> {
        let (id, before) = self.existing(need(raw, "id", "edit")?)?;
        let find = need(raw, "find", "edit")?;
        let replace = need(raw, "replace", "edit")?;
        let seen = match self.seen.get(&id) {
            None => {
                return Err(
                    "you have not read this note in this conversation; read it first".to_owned(),
                )
            }
            Some(seen) if seen.text != before => {
                return Err("this note changed since you read it; read it again".to_owned())
            }
            Some(seen) => seen,
        };
        if find.is_empty() {
            return Err("the find text is empty".to_owned());
        }
        match occurrences(&before, find) {
            0 => return Err("the find text does not occur in the note".to_owned()),
            1 => {}
            count => {
                return Err(format!(
                    "the find text occurs {count} times; include more surrounding text so it occurs exactly once"
                ))
            }
        }
        let at = before.find(find).unwrap_or(0);
        let start = before[..at].chars().count();
        if !seen.covers(start, start + find.chars().count()) {
            return Err(
                "you have not read the part of this note the find text is in; read it (with offset) first"
                    .to_owned(),
            );
        }
        let after = before.replacen(find, replace, 1);
        if after == before {
            return Err("the replacement does not change the note".to_owned());
        }
        Ok(Operation::Edit { id, before, after })
    }

    fn rename(&mut self, raw: &Map<String, Value>) -> Result<Operation, String> {
        let (from, before) = self.existing(need(raw, "id", "rename")?)?;
        let title = need(raw, "title", "rename")?;
        check_title(title)?;
        let to = make_id(&split_id(&from).0, title);
        if to == from {
            return Err("the new title is the note's current title".to_owned());
        }
        self.id_free(&to, Some(&from))?;
        Ok(Operation::Rename {
            from,
            to,
            before: Some(before),
        })
    }

    fn move_note(&mut self, raw: &Map<String, Value>) -> Result<Operation, String> {
        let (from, before) = self.existing(need(raw, "id", "move")?)?;
        let folder = need(raw, "folder", "move")?;
        self.store.check_note_folder(folder)?;
        let to = moved_note_id(&from, folder);
        if to == from {
            return Err("the note is already in that folder".to_owned());
        }
        self.id_free(&to, Some(&from))?;
        Ok(Operation::Move {
            from,
            to,
            before: Some(before),
        })
    }
}
