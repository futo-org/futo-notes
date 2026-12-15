//! The names of the files FUTO Notes itself keeps inside a vault, beside the
//! notes. A reset that may remove only what the app owns (an adopted folder,
//! `LocalNoteStore::reset`) reads them from here, as do their writers.

/// Sync's checkpoint, in the vault root.
pub const SYNC_STATE_FILE: &str = ".e2ee-state.json";
/// Sync's checkpoint as older versions wrote it, still read when the current
/// one is absent, in the vault root.
pub const LEGACY_SYNC_STATE_FILE: &str = ".app-state.json";
/// Sync's per-object ancestry record, in the vault root.
pub const SYNC_ANCESTRY_FILE: &str = ".e2ee-ancestry.json";
/// The legacy `.txt` import's done-marker, in the vault root.
pub const TXT_MIGRATION_SENTINEL: &str = ".txt-migration-done";

pub fn is_sync_claim_name(name: &str) -> bool {
    name.strip_prefix(".sf-tomb-").is_some_and(|digest| {
        let digest = digest.strip_suffix(".path").unwrap_or(digest);
        digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

pub fn is_parked_backup_name(name: &str) -> bool {
    name.strip_prefix(".sf-bak-")
        .is_some_and(|numbers| is_writer_sequence(numbers.strip_suffix(".path").unwrap_or(numbers)))
}

pub fn is_write_temp_name(name: &str) -> bool {
    name.strip_prefix(".sf-wtmp-")
        .is_some_and(is_writer_sequence)
}

fn is_writer_sequence(numbers: &str) -> bool {
    let mut groups = numbers.split('-');
    (2..=3).contains(&groups.clone().count()) && groups.all(is_decimal)
}

fn is_decimal(number: &str) -> bool {
    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}
