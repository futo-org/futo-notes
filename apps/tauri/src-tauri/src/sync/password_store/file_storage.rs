//! Where this device's sync secrets are, for the quiet Settings line that says
//! they are in the fallback file.

use tauri::AppHandle;

use crate::background_tasks::blocking;

#[cfg(debug_assertions)]
use super::qa_store;
use super::{device_store, HostedSlot};

/// Whether a stored entry holds no secret: the device store's own bookkeeping
/// (`~`-prefixed tombstones and marker) or the hosted "sign in fresh" flag.
pub(super) fn holds_no_secret(account: &str) -> bool {
    account.starts_with('~')
        || account
            .strip_prefix(HostedSlot::FreshSignIn.prefix())
            .is_some_and(|rest| rest.starts_with('|'))
}

/// Whether this device keeps its sync secrets in the fallback file (no OS
/// secret store), for the quiet Settings line that says so. A debug build
/// holding them in memory (`FUTO_QA_EPHEMERAL_SECRETS=1`) answers for the
/// store it actually uses: not the file.
#[tauri::command]
pub async fn e2ee_secrets_in_file(app: AppHandle) -> Result<bool, String> {
    #[cfg(debug_assertions)]
    if qa_store::from_env().is_some() {
        return Ok(false);
    }
    let device = device_store(&app)?;
    blocking(move || Ok(device.secrets_in_file())).await
}
