//! The encrypted name a folder record carries, and which folders have one.

use super::*;

pub(in crate::sync) fn record_name(folder: &str) -> String {
    format!("{folder}/{RECORD_LEAF}")
}

/// A folder path this engine records: every component visible (not
/// dot-prefixed), and a note inside it a path every platform can hold. The
/// same rule decides which folders push records and which pulled records are
/// honoured, so a record never names a folder its own client would not.
pub(super) fn portable_folder(folder: &str) -> Option<String> {
    if folder.is_empty() || folder.contains('\\') {
        return None;
    }
    if folder
        .split('/')
        .any(|component| component.is_empty() || component.starts_with('.'))
    {
        return None;
    }
    match classify_incoming_sync_path(&format!("{folder}/note.md")) {
        IncomingSyncPath::Accept => Some(folder.to_owned()),
        IncomingSyncPath::Sanitize(healed) => healed
            .strip_suffix("/note.md")
            .filter(|healed| !healed.is_empty())
            .map(str::to_owned),
        IncomingSyncPath::Ignore(_) | IncomingSyncPath::Reject(_) => None,
    }
}

/// Whether a local folder takes part in folder sync. Only an exactly portable
/// name does: a folder whose notes would be renamed on the way in is not one
/// this device can record under its own name.
pub(in crate::sync) fn is_recordable(folder: &str) -> bool {
    portable_folder(folder).as_deref() == Some(folder)
}

/// What a decrypted object's name says about folder records.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::sync) enum RecordName {
    NotARecord,
    Folder(String),
    Unusable,
}

pub(in crate::sync) fn parse_record_name(name: &str) -> RecordName {
    let Some(folder) = name
        .strip_suffix(RECORD_LEAF)
        .and_then(|rest| rest.strip_suffix('/'))
    else {
        return if name == RECORD_LEAF {
            RecordName::Unusable
        } else {
            RecordName::NotARecord
        };
    };
    portable_folder(folder).map_or(RecordName::Unusable, RecordName::Folder)
}
