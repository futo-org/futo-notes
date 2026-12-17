//! search_notes / list_notes / read_note implementations.
use futo_notes_model::{resolve_wikilink, split_id};
use futo_notes_store::LocalNoteStore;
use serde_json::{json, Value};

use super::ReadOutcome;

/// Every result stays under this many characters.
const RESULT_CAP: usize = 15_500;
const SNIPPET_CHARS: usize = 240;
const PART_CHARS: usize = 12_000;
const LIST_PAGE: usize = 200;
const FOLDER_CAP: usize = 500;

fn uint(args: &Value, key: &str) -> Option<u64> {
    let value = args.get(key)?;
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

fn error(message: String) -> Value {
    json!({ "error": message })
}

pub(super) fn search(store: &LocalNoteStore, args: &Value) -> Value {
    let Some(query) = args.get("query").and_then(Value::as_str) else {
        return error("query is required".to_owned());
    };
    let limit = uint(args, "limit").unwrap_or(10).clamp(1, 50) as usize;
    let found = match store.search(query, Some(limit)) {
        Ok(found) => found,
        Err(message) => return error(format!("search failed: {message}")),
    };
    let mut hits = Vec::new();
    for hit in found {
        let Ok(Some(text)) = store.read_existing(&hit.note_id) else {
            continue;
        };
        let (folder, title) = split_id(&hit.note_id);
        hits.push(json!({
            "id": hit.note_id, "title": title, "folder": folder,
            "snippet": snippet(&text, query),
        }));
    }
    if hits.is_empty() {
        return json!({"hits": [], "note": "No matches. The index can lag a moment after changes; try other words, or list_notes."});
    }
    let more = hits.len() == limit;
    loop {
        let mut result = json!({ "hits": hits });
        if more {
            result["more"] = json!("Ask with a higher limit (max 50) or different words for more.");
        }
        if hits.len() <= 1 || result.to_string().chars().count() <= RESULT_CAP {
            return result;
        }
        hits.pop();
    }
}

/// At most 240 chars centred on the first query word (2+ chars), whitespace collapsed.
fn snippet(text: &str, query: &str) -> String {
    let chars: Vec<char> = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let lower: Vec<char> = chars.iter().map(|c| fold(*c)).collect();
    let found = query
        .split_whitespace()
        .map(|word| word.chars().map(fold).collect::<Vec<char>>())
        .filter(|word| word.len() >= 2)
        .filter_map(|word| {
            lower
                .windows(word.len())
                .position(|window| window == word.as_slice())
                .map(|at| (at, word.len()))
        })
        .min_by_key(|(at, _)| *at);
    let start = found.map_or(0, |(at, len)| {
        at.saturating_sub((SNIPPET_CHARS - len.min(SNIPPET_CHARS)) / 2)
    });
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let start = start.min(end);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

pub(super) fn list(store: &LocalNoteStore, args: &Value) -> Value {
    let folder = args.get("folder").and_then(Value::as_str).unwrap_or("");
    let offset = uint(args, "offset").unwrap_or(0) as usize;
    let snapshot = match store.snapshot() {
        Ok(snapshot) => snapshot,
        Err(message) => return error(message),
    };
    if !folder.is_empty() && !snapshot.folders.iter().any(|name| name == folder) {
        return error(format!("no folder named {folder}"));
    }
    let notes: Vec<_> = snapshot
        .notes
        .iter()
        .filter(|note| note.folder == folder)
        .collect();
    let total = notes.len();
    let (mut page, mut folders) = (LIST_PAGE, FOLDER_CAP);
    loop {
        let shown: Vec<Value> = notes
            .iter()
            .skip(offset)
            .take(page)
            .map(|note| {
                json!({"id": note.id, "title": note.title, "modified": date(note.modified_ms)})
            })
            .collect();
        let next = offset + shown.len();
        let mut result = json!({
            "folders": snapshot.folders.iter().take(folders).collect::<Vec<_>>(),
            "folder": folder,
            "notes": shown,
            "total": total,
            "next_offset": (next < total).then_some(next),
        });
        if snapshot.folders.len() > folders {
            result["folders_truncated"] = json!(true);
        }
        if (page <= 1 && folders <= 1) || result.to_string().chars().count() <= RESULT_CAP {
            return result;
        }
        page = (page * 3 / 4).max(1);
        folders = (folders * 3 / 4).max(1);
    }
}

/// `YYYY-MM-DD` (UTC) from unix milliseconds.
fn date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(super) fn read(store: &LocalNoteStore, args: &Value) -> ReadOutcome {
    let missing = |id: &str| ReadOutcome {
        result: error(format!(
            "no note with id {id}; use search_notes or list_notes"
        ))
        .to_string(),
        seen: None,
    };
    let Some(asked) = args.get("id").and_then(Value::as_str) else {
        return ReadOutcome {
            result: error("id is required".to_owned()).to_string(),
            seen: None,
        };
    };
    let offset = uint(args, "offset").unwrap_or(0) as usize;
    // Only a listed note, by its exact id: a case-insensitive disk would read "plan" as
    // "Plan", and a path the listing hides (".private/x") must stay unreadable.
    let snapshot = match store.snapshot() {
        Ok(snapshot) => snapshot,
        Err(message) => {
            return ReadOutcome {
                result: error(message).to_string(),
                seen: None,
            };
        }
    };
    let all_ids: Vec<String> = snapshot.notes.into_iter().map(|note| note.id).collect();
    let Some(id) = resolve_wikilink(asked, &all_ids) else {
        return missing(asked);
    };
    let Ok(Some(text)) = store.read_existing(&id) else {
        return missing(asked);
    };
    let (folder, title) = split_id(&id);
    let total = text.chars().count();
    let mut take = PART_CHARS;
    let (result, next) = loop {
        let part: String = text.chars().skip(offset).take(take).collect();
        let next = offset + part.chars().count();
        let result = json!({
            "id": id, "title": title, "folder": folder, "text": part,
            "offset": offset, "total_chars": total,
            "next_offset": (next < total).then_some(next),
        })
        .to_string();
        if take <= 1 || result.chars().count() <= RESULT_CAP + 400 {
            break (result, next);
        }
        take = take * 4 / 5;
    };
    ReadOutcome {
        result,
        seen: Some(super::Delivered::new(
            id,
            text,
            offset.min(total),
            next.min(total),
        )),
    }
}
