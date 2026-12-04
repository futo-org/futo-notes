//! The hosted storage refresh token and its region, in their own 0600 file
//! beside the credential.
//!
//! Only a server that keeps blobs in a region (the hosted service) issues
//! one. The engine spends it through [`VaultSecrets`]: it rotates on every
//! exchange, and the engine writes the replacement here before it uses the
//! access token that came with it, so every write is durable (temporary file,
//! fsync, rename, fsync of the directory) before it returns.
//!
//! The vault key and the session token stay in `credentials.json`; this store
//! keeps only the two storage slots the engine reads.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use futo_notes_core::e2ee::KEY_BYTES;
use futo_notes_sync::VaultSecrets;
use serde::{Deserialize, Serialize};

pub(super) const STORAGE_FILE: &str = "storage-token.json";

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    region_endpoint: Option<String>,
}

pub struct StorageSecrets {
    path: PathBuf,
    /// One read-modify-write at a time: the two slots share the file.
    writes: Mutex<()>,
}

impl StorageSecrets {
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            path: dir.join(STORAGE_FILE),
            writes: Mutex::new(()),
        }
    }

    fn read(&self) -> Result<File, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|error| error.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(File::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update(&self, change: impl FnOnce(&mut File)) -> Result<(), String> {
        let _one = self.writes.lock().unwrap_or_else(PoisonError::into_inner);
        let mut file = self.read()?;
        change(&mut file);
        if file.refresh_token.is_none() && file.region_endpoint.is_none() {
            return match std::fs::remove_file(&self.path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(error.to_string())
                }
                _ => Ok(()),
            };
        }
        let json = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
        super::write_private(&self.path, &json).map_err(|error| error.to_string())
    }
}

impl VaultSecrets for StorageSecrets {
    // The key and the session token live in the credential file.
    fn vault_key(&self) -> Result<Option<[u8; KEY_BYTES]>, String> {
        Ok(None)
    }
    fn set_vault_key(&self, _key: &[u8; KEY_BYTES]) -> Result<(), String> {
        Err("the CLI keeps the vault key in its credential file".into())
    }
    fn delete_vault_key(&self) -> Result<(), String> {
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_session_token(&self, _token: &str) -> Result<(), String> {
        Err("the CLI keeps the session token in its credential file".into())
    }
    fn delete_session_token(&self) -> Result<(), String> {
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), String> {
        Ok(())
    }

    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        Ok(self.read()?.refresh_token)
    }
    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        self.update(|file| file.refresh_token = Some(token.to_owned()))
    }
    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        self.update(|file| file.refresh_token = None)
    }
    fn region_endpoint(&self) -> Result<Option<String>, String> {
        Ok(self.read()?.region_endpoint)
    }
    fn set_region_endpoint(&self, endpoint: &str) -> Result<(), String> {
        self.update(|file| file.region_endpoint = Some(endpoint.to_owned()))
    }
    fn delete_region_endpoint(&self) -> Result<(), String> {
        self.update(|file| file.region_endpoint = None)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn the_token_is_private_overwritten_in_place_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("futo-cli-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = StorageSecrets::in_dir(&dir);
        assert_eq!(store.storage_refresh_token().unwrap(), None);

        store.set_storage_refresh_token("one").unwrap();
        store.set_region_endpoint("https://eu.example").unwrap();
        store.set_storage_refresh_token("two").unwrap();
        let path = dir.join(STORAGE_FILE);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // A second handle reads what the first wrote: the file is the truth.
        let again = StorageSecrets::in_dir(&dir);
        assert_eq!(
            again.storage_refresh_token().unwrap().as_deref(),
            Some("two")
        );
        assert_eq!(
            again.region_endpoint().unwrap().as_deref(),
            Some("https://eu.example")
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        store.delete_storage_refresh_token().unwrap();
        store.delete_region_endpoint().unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
