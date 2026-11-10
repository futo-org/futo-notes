use futo_notes_core::crash_report_scrub::{scrub_crash_report, CrashReportScrubContext};

use crate::{vault, LocalNoteStore, NoteSortOrder};

impl LocalNoteStore {
    /// `report_json` with this vault's paths and names, the home directory and
    /// the OS username replaced by placeholders (`futo_notes_core::crash_report_scrub`).
    /// `None` for a report that is not a JSON object: the caller skips it and
    /// never sends the unscrubbed text. A vault that cannot be listed still
    /// has its paths scrubbed, only without known names. Walks the vault.
    pub fn scrub_crash_report(&self, report_json: &str) -> Option<String> {
        let (note_ids, folder_paths) =
            vault::note_order_and_folders(self.root(), NoteSortOrder::default());
        let context = CrashReportScrubContext {
            vault_root: self.root().to_string_lossy().into_owned(),
            home_directory: environment_value(&["HOME", "USERPROFILE"]),
            os_username: environment_value(&["USER", "USERNAME"]),
            note_ids,
            folder_paths,
        };
        scrub_crash_report(report_json, &context)
    }
}

/// The first of `names` set to a non-empty value.
fn environment_value(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}
