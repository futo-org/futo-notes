//! The spellings of the vault and home directories beyond the caller's own
//! and canonical ones: names the OS links to the same directory, and an iOS
//! app container under the id it had before an update.

/// Prefixes that name one directory through links the OS keeps: Android
/// shared storage (`/sdcard` → `/storage/self/primary` → `/storage/emulated/0`)
/// and the first user's app-private storage, Apple's `/var` and `/tmp` inside
/// `/private`. An error can use either side, whichever the app holds.
const LINKED_PREFIXES: [&[&str]; 4] = [
    &[
        "/storage/emulated/0",
        "/storage/self/primary",
        "/sdcard",
        "/mnt/sdcard",
    ],
    &["/data/user/0", "/data/data"],
    &["/var", "/private/var"],
    &["/tmp", "/private/tmp"],
];

/// The directory holding iOS app data containers, each named by a UUID that
/// can change when the app is updated: a report written before an update
/// names the old one.
const IOS_CONTAINER_PARENT: &str = "/Containers/Data/Application/";
const CONTAINER_ID_LENGTH: usize = 36;

/// `given`, each with its linked spellings, then each of those under every
/// other container id `report` mentions. Empty spellings are dropped.
pub(super) fn every_spelling<'a>(
    given: impl IntoIterator<Item = &'a String>,
    report: &str,
) -> Vec<String> {
    let mut spellings = Vec::new();
    for spelling in given {
        add(&mut spellings, spelling.clone());
        for linked in linked_spellings(spelling) {
            add(&mut spellings, linked);
        }
    }
    let mentioned_ids = container_ids(report);
    for spelling in spellings.clone() {
        for id in &mentioned_ids {
            if let Some(other) = with_container_id(&spelling, id) {
                add(&mut spellings, other);
            }
        }
    }
    spellings
}

fn add(spellings: &mut Vec<String>, spelling: String) {
    if !spelling.is_empty() && !spellings.contains(&spelling) {
        spellings.push(spelling);
    }
}

fn linked_spellings(path: &str) -> Vec<String> {
    let mut linked = Vec::new();
    for prefixes in LINKED_PREFIXES {
        let Some(rest) = prefixes.iter().find_map(|prefix| {
            path.strip_prefix(prefix)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        }) else {
            continue;
        };
        linked.extend(prefixes.iter().map(|prefix| format!("{prefix}{rest}")));
    }
    linked
}

/// Each distinct container id that follows [`IOS_CONTAINER_PARENT`] in `text`.
fn container_ids(text: &str) -> Vec<&str> {
    let mut ids: Vec<&str> = Vec::new();
    for (index, _) in text.match_indices(IOS_CONTAINER_PARENT) {
        let start = index + IOS_CONTAINER_PARENT.len();
        if let Some(id) = container_id_at(text, start) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

/// `path` with its container id replaced by `id`, when it has another one.
fn with_container_id(path: &str, id: &str) -> Option<String> {
    let start = path.find(IOS_CONTAINER_PARENT)? + IOS_CONTAINER_PARENT.len();
    let own = container_id_at(path, start)?;
    (!own.eq_ignore_ascii_case(id)).then(|| {
        format!(
            "{}{id}{}",
            &path[..start],
            &path[start + CONTAINER_ID_LENGTH..]
        )
    })
}

/// The UUID (`8-4-4-4-12` hex digits) at `text[start..]`.
fn container_id_at(text: &str, start: usize) -> Option<&str> {
    let id = text.get(start..start + CONTAINER_ID_LENGTH)?;
    let is_uuid = id.bytes().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    });
    is_uuid.then_some(id)
}
