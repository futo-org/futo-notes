use std::path::Path;

use futo_notes_core::crash_report_scrub::{
    is_crash_report_name, scrub_crash_report, CrashReportScrubContext,
};

use crate::{vault, LocalNoteStore, NoteSortOrder};

impl LocalNoteStore {
    /// Leaves reports pending when the vault cannot supply names for scrubbing.
    pub fn scrub_crash_report_with_vault_listing(
        &self,
        filename: &str,
        report_json: &str,
    ) -> Option<String> {
        self.scrub_vault_crash_report(filename, report_json, true)
    }

    /// `report_json` with this vault's paths and names, the home directory and
    /// the OS username replaced by placeholders (`futo_notes_core::crash_report_scrub`).
    /// `None` for an unrecognized filename or a report that is not a JSON object.
    /// An unlistable vault still has its paths scrubbed, without known names. The vault and home
    /// are also matched in their canonical spelling, which an OS error can
    /// use instead (iOS `/private/var/…`, a symlinked Documents folder).
    /// Walks the vault.
    pub fn scrub_crash_report(&self, filename: &str, report_json: &str) -> Option<String> {
        self.scrub_vault_crash_report(filename, report_json, false)
    }

    fn scrub_vault_crash_report(
        &self,
        filename: &str,
        report_json: &str,
        require_vault_listing: bool,
    ) -> Option<String> {
        if !is_crash_report_name(filename) {
            return None;
        }
        let root = self.root();
        let (note_ids, folder_paths) = if require_vault_listing {
            vault::list_vault_names(root)?
        } else {
            vault::note_order_and_folders(root, NoteSortOrder::default())
        };
        scrub_crash_report(
            report_json,
            &vault_crash_report_context(root, note_ids, folder_paths),
        )
    }
}

fn vault_crash_report_context(
    root: &Path,
    note_ids: Vec<String>,
    folder_paths: Vec<String>,
) -> CrashReportScrubContext {
    let vault_root = root.to_string_lossy().into_owned();
    let home_directory = environment_value(&["HOME", "USERPROFILE"]);
    CrashReportScrubContext {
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
