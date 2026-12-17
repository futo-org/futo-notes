//! The owner check the frontend asks before a Full reset stops sync.

use futo_notes_store::ResetError;
use tauri::{AppHandle, State};

use super::{store, ResetFailure};
use crate::application_state::AppState;
use crate::background_tasks::blocking;

/// Whether `local_notes_reset` would be refused by the folder owner rule, asked
/// the same way and writing nothing. The frontend asks it before it pauses or
/// disconnects sync, so a refused reset leaves sync, its password and every file
/// as they were (docs/spec/app/vault-location.md, "a Full reset ... asks it first").
#[tauri::command]
pub async fn local_notes_reset_check(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), ResetFailure> {
    // Before the store: its open refuses such a folder too, as a plain failure.
    if let Some(reason) = crate::vault_location::folder_owner::reset_refusal(&app) {
        return Err(ResetFailure::Refused { reason });
    }
    let store = store(&app, &state)?;
    blocking(move || Ok(store.check_reset()))
        .await?
        .map_err(|error| match error {
            ResetError::Refused(reason) => ResetFailure::Refused { reason },
            ResetError::Failed(reason) | ResetError::Incomplete { reason, .. } => {
                ResetFailure::Failed { reason }
            }
        })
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
