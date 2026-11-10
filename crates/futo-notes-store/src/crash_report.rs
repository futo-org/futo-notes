use futo_notes_core::crash_report_scrub::{scrub_crash_report, CrashReportScrubContext};

use crate::{vault, LocalNoteStore, NoteSortOrder};

impl LocalNoteStore {
    /// `report_json` with this vault's paths and names, the home directory and
    /// the OS username replaced by placeholders (`futo_notes_core::crash_report_scrub`).
    /// `None` for a report that is not a JSON object: the caller skips it and
    /// never sends the unscrubbed text. A vault that cannot be listed still
    /// has its paths scrubbed, only without known names. The vault and home
    /// are also matched in their canonical spelling, which an OS error can
    /// use instead (iOS `/private/var/…`, a symlinked Documents folder).
    /// Walks the vault.
    pub fn scrub_crash_report(&self, report_json: &str) -> Option<String> {
        let (note_ids, folder_paths) =
            vault::note_order_and_folders(self.root(), NoteSortOrder::default());
        let vault_root = self.root().to_string_lossy().into_owned();
        let home_directory = environment_value(&["HOME", "USERPROFILE"]);
        let context = CrashReportScrubContext {
            vault_root_aliases: canonical_alias(&vault_root).into_iter().collect(),
            home_directory_aliases: home_directory
                .as_deref()
                .and_then(canonical_alias)
                .into_iter()
                .collect(),
            vault_root,
            home_directory,
            os_username: environment_value(&["USER", "USERNAME"]),
            note_ids,
            folder_paths,
        };
        scrub_crash_report(report_json, &context)
    }
}

/// `path`'s canonical spelling when it exists and differs from `path`.
fn canonical_alias(path: &str) -> Option<String> {
    let canonical = std::fs::canonicalize(path).ok()?;
    let canonical = canonical.to_string_lossy();
    (canonical != path).then(|| canonical.into_owned())
}

/// The first of `names` set to a non-empty value.
fn environment_value(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}
