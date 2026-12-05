//! The paired credential: what `auth pair` redeemed, kept for every later
//! `sync`. It holds a session token and the vault key, so it lives in its own
//! file beside the configuration — never in it — readable only by the user
//! (0600) and written atomically. On the hosted service the storage refresh
//! token sits beside it in `storage.rs`'s file.

use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futo_notes_sync::{HostedCredentials, PairedCredentials, PairingAccess};
use serde::{Deserialize, Serialize};

use crate::config;
use crate::error::{CliError, CliResult};
use crate::i18n::tf;

mod storage;

pub use storage::StorageSecrets;

const CREDENTIALS_FILE: &str = "credentials.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    server_url: String,
    token: String,
    user_id: String,
    collection_id: String,
    /// Standard base64 of the 32-byte key.
    vault_key: String,
    access: PairingAccess,
    /// The server keeps blobs in a region (hosted): connect with the storage
    /// token file. Absent in a file from a self-hosted pairing.
    #[serde(default)]
    regional: bool,
}

/// A stored credential, ready to connect.
pub struct Stored {
    pub access: PairingAccess,
    credentials: HostedCredentials,
}

impl Stored {
    pub fn into_hosted(self) -> HostedCredentials {
        self.credentials
    }
}

pub fn save(paired: &PairedCredentials) -> CliResult<()> {
    save_to(&config::config_dir()?, paired)
}

/// `None` when there is no credential file.
pub fn load() -> CliResult<Option<Stored>> {
    load_from(&config::config_dir()?)
}

/// Removes the credential file and the storage token beside it; a missing
/// one is already removed.
pub fn delete() -> CliResult<()> {
    let dir = config::config_dir()?;
    for name in [storage::STORAGE_FILE, CREDENTIALS_FILE] {
        match std::fs::remove_file(dir.join(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(CliError::io(error))
            }
            _ => {}
        }
    }
    Ok(())
}

/// Keeps the storage refresh token (when there is one) before the
/// credential, so a credential that says `regional` always has its token.
fn save_to(dir: &Path, paired: &PairedCredentials) -> CliResult<()> {
    std::fs::create_dir_all(dir).map_err(CliError::io)?;
    if let Some(token) = &paired.storage_refresh_token {
        futo_notes_sync::VaultSecrets::set_storage_refresh_token(
            &StorageSecrets::in_dir(dir),
            token,
        )
        .map_err(CliError::io)?;
    }
    let file = File {
        schema_version: SCHEMA_VERSION,
        server_url: paired.server_url.clone(),
        token: paired.token.clone(),
        user_id: paired.user_id.clone(),
        collection_id: paired.collection_id.clone(),
        vault_key: STANDARD.encode(paired.vault_key),
        access: paired.access,
        regional: paired.regional(),
    };
    let json = serde_json::to_string_pretty(&file).map_err(CliError::io)?;
    write_private(&dir.join(CREDENTIALS_FILE), json.as_bytes()).map_err(CliError::io)
}

/// Writes a temporary file created 0600 from the start (never briefly
/// world-readable), syncs it, and renames it over `path`.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn load_from(dir: &Path) -> CliResult<Option<Stored>> {
    let path = dir.join(CREDENTIALS_FILE);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(CliError::io(error)),
    };
    let unreadable = |detail: String| {
        CliError::io(tf(
            "cli.errors.credentialsUnreadable",
            &[("path", &path.display().to_string()), ("detail", &detail)],
        ))
    };
    let file: File = serde_json::from_str(&raw).map_err(|error| unreadable(error.to_string()))?;
    if file.schema_version != SCHEMA_VERSION {
        return Err(unreadable(format!("schemaVersion {}", file.schema_version)));
    }
    let vault_key: [u8; 32] = STANDARD
        .decode(&file.vault_key)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| unreadable("vault_key".into()))?;
    Ok(Some(Stored {
        access: file.access,
        credentials: HostedCredentials {
            server_url: file.server_url,
            token: file.token,
            user_id: file.user_id,
            collection_id: file.collection_id,
            vault_key,
            regional_storage: file.regional.then(|| {
                Arc::new(StorageSecrets::in_dir(dir)) as Arc<dyn futo_notes_sync::VaultSecrets>
            }),
        },
    }))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "futo-cli-credentials-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn paired() -> PairedCredentials {
        PairedCredentials {
            server_url: "http://127.0.0.1:3131".into(),
            token: "agent-token".into(),
            user_id: "user".into(),
            collection_id: "collection".into(),
            vault_key: [9; 32],
            access: PairingAccess::Read,
            storage_refresh_token: None,
        }
    }

    #[test]
    fn a_saved_credential_is_private_and_round_trips() {
        let dir = temp_dir("round-trip");
        save_to(&dir, &paired()).unwrap();
        let path = dir.join(CREDENTIALS_FILE);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["schemaVersion"], 1);
        assert_eq!(raw["server_url"], "http://127.0.0.1:3131");
        assert_eq!(raw["access"], "read");
        assert_eq!(raw["vault_key"], STANDARD.encode([9u8; 32]));

        // Overwriting keeps it private and leaves no temporary file behind.
        save_to(&dir, &paired()).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        let stored = load_from(&dir).unwrap().unwrap();
        assert_eq!(stored.access, PairingAccess::Read);
        let hosted = stored.into_hosted();
        assert_eq!(hosted.token, "agent-token");
        assert_eq!(hosted.vault_key, [9; 32]);
        assert!(hosted.regional_storage.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_regional_credential_keeps_its_storage_token_beside_it() {
        let dir = temp_dir("regional");
        let paired = PairedCredentials {
            storage_refresh_token: Some("refresh".into()),
            ..paired()
        };
        save_to(&dir, &paired).unwrap();
        let raw = std::fs::read_to_string(dir.join(CREDENTIALS_FILE)).unwrap();
        assert!(!raw.contains("refresh\""), "{raw}");

        let storage = load_from(&dir)
            .unwrap()
            .unwrap()
            .into_hosted()
            .regional_storage
            .expect("a regional credential connects with its storage token");
        assert_eq!(
            storage.storage_refresh_token().unwrap().as_deref(),
            Some("refresh")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_file_is_none_and_a_damaged_one_an_error() {
        let dir = temp_dir("damaged");
        assert!(load_from(&dir).unwrap().is_none());
        std::fs::write(dir.join(CREDENTIALS_FILE), "{}").unwrap();
        assert!(load_from(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
