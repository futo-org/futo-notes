//! The owner check the frontend asks before a Full reset stops sync.

use tauri::AppHandle;

use super::ResetFailure;
use crate::background_tasks::blocking;

/// Whether `local_notes_reset` would be refused by the folder owner rule, read as
/// far as the reset clears and writing nothing: it opens no store, so it creates
/// no folder and writes no mark. The frontend asks it before it pauses or
/// disconnects sync, so a refused reset leaves sync, its password and every file
/// as they were (docs/spec/app/vault-location.md, "a Full reset ... asks it first").
/// A folder that cannot be resolved passes: the wipe reports that.
#[tauri::command]
pub async fn local_notes_reset_check(app: AppHandle) -> Result<(), ResetFailure> {
    match blocking(move || Ok(crate::vault_location::folder_owner::reset_refusal(&app))).await? {
        Some(reason) => Err(ResetFailure::Refused { reason }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::ResetFailure;

    /// The frontend tells a refused reset by `kind` (fullResetFailureMessage.ts).
    #[test]
    fn a_refused_reset_goes_on_the_wire_as_kind_refused() {
        let wire = serde_json::to_value(ResetFailure::Refused {
            reason: "production install".into(),
        })
        .unwrap();
        assert_eq!(
            wire,
            serde_json::json!({ "kind": "refused", "reason": "production install" })
        );
    }
}
