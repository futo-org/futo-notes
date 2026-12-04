use futo_notes_core::crash_report_scrub::{scrub_crash_report, CrashReportScrubContext};
use futo_notes_core::files::write_atomic_bytes;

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

    /// Rewrites every pending `.crashlogs/*.json` report in this vault in its
    /// scrubbed form. A vault migration calls it before copying: a report only
    /// knows the root and note names it was written under, and the migrated
    /// vault's store cannot recognise the old ones. A report that does not
    /// parse is left alone (readers skip it and never send it). Idempotent.
    pub(crate) fn scrub_pending_crash_reports(&self) -> Result<(), String> {
        let directory = self.root().join(CRASH_LOG_DIRECTORY);
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("unable to read the pending crash reports: {error}")),
        };
        for entry in entries {
            let path = entry
                .map_err(|error| format!("unable to read the pending crash reports: {error}"))?
                .path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json")
                || !path.is_file()
            {
                continue;
            }
            let original = std::fs::read_to_string(&path)
                .map_err(|error| format!("unable to read a pending crash report: {error}"))?;
            match self.scrub_crash_report(&original) {
                Some(scrubbed) if scrubbed != original => {
                    write_atomic_bytes(&path, scrubbed.as_bytes())?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

const CRASH_LOG_DIRECTORY: &str = ".crashlogs";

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
