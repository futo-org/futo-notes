//! Replaces user data in a crash report with placeholders before anyone sees
//! or sends it. Pure and stateless: the caller gathers the context
//! (`futo-notes-store` does, from the vault it owns) and every shell reaches
//! this through that workflow.
//!
//! The rules, in the order they run on one string:
//! 1. a path under the vault root becomes `<vault>/<folder>/<note>.md`
//!    (`<file>.<ext>` for a non-note file, `<file>` with no extension);
//! 2. the home directory becomes `<home>`;
//! 3. the OS username becomes `<username>`, only as a whole path segment;
//! 4. in the message fields only, a bare note or folder name becomes `<note>`
//!    or `<folder>` (best effort, see [`is_matchable_bare_name`]).
//!
//! `route` gets its own structural rule, and the user-typed fields are left
//! as the user wrote them. Text that cannot be recognised as user data — note
//! content quoted inside an error message — is not detected.

use serde_json::Value;

use scrubber::Scrubber;

mod relative_path;
mod scrubber;
mod text_matching;

/// What the scrubber knows about the user's machine and vault.
#[derive(Debug, Clone, Default)]
pub struct CrashReportScrubContext {
    /// The vault's absolute root path. Empty disables the vault rule.
    pub vault_root: String,
    /// Other spellings of the same root, such as its canonical form
    /// (`/private/var/…` for iOS's `/var/…`, a resolved symlink).
    pub vault_root_aliases: Vec<String>,
    pub home_directory: Option<String>,
    /// Other spellings of the home directory.
    pub home_directory_aliases: Vec<String>,
    pub os_username: Option<String>,
    /// Vault-relative note ids, `/`-separated, without the `.md` extension.
    pub note_ids: Vec<String>,
    /// Vault-relative folder paths, `/`-separated.
    pub folder_paths: Vec<String>,
}

/// Fields the user typed into the crash dialog; sent as written.
const USER_TYPED_FIELDS: [&str; 2] = ["user_description", "user_note"];
/// Fields holding the error message, the only ones searched for bare names.
const MESSAGE_FIELDS: [&str; 2] = ["error", "message"];

const VAULT_PLACEHOLDER: &str = "<vault>";
const HOME_PLACEHOLDER: &str = "<home>";
const USERNAME_PLACEHOLDER: &str = "<username>";
const NOTE_PLACEHOLDER: &str = "<note>";
const FOLDER_PLACEHOLDER: &str = "<folder>";
const FILE_PLACEHOLDER: &str = "<file>";
const LONGEST_KEPT_EXTENSION: usize = 8;
const SHORTEST_BARE_NAME: usize = 4;

/// The scrubbed report, or `None` when `report_json` is not a JSON object.
/// `None` means the caller must skip the report: there is no unscrubbed
/// fallback.
pub fn scrub_crash_report(report_json: &str, context: &CrashReportScrubContext) -> Option<String> {
    let Ok(Value::Object(mut report)) = serde_json::from_str::<Value>(report_json) else {
        return None;
    };
    let scrubber = Scrubber::new(context);
    let original_messages: Vec<String> = MESSAGE_FIELDS
        .iter()
        .filter_map(|field| report.get(*field)?.as_str().map(str::to_owned))
        .filter(|message| !message.is_empty())
        .collect();

    for (key, value) in &mut report {
        let key = key.as_str();
        if USER_TYPED_FIELDS.contains(&key) {
            continue;
        }
        match (key, value) {
            ("route", Value::String(route)) => *route = scrub_route(route),
            ("stack", Value::String(stack)) => {
                // Android and Chromium stacks repeat the message on their first
                // line; give it the message's scrubbed form, then path rules.
                for original in &original_messages {
                    let scrubbed = scrubber.scrub_message(original);
                    *stack = stack.replace(original.as_str(), &scrubbed);
                }
                *stack = scrubber.scrub_paths(stack);
            }
            (key, Value::String(text)) if MESSAGE_FIELDS.contains(&key) => {
                *text = scrubber.scrub_message(text);
            }
            (_, value) => scrubber.scrub_value(value),
        }
    }
    serde_json::to_string(&Value::Object(report)).ok()
}

/// `/note/<id>` names a note; every other route is app structure.
fn scrub_route(route: &str) -> String {
    match route.strip_prefix("/note/") {
        Some("new") | None => route.to_owned(),
        Some(_) => format!("/note/{NOTE_PLACEHOLDER}"),
    }
}

#[cfg(test)]
mod tests;
