use serde::{Deserialize, Serialize};

use super::cipher::{aes_gcm_decrypt, aes_gcm_encrypt, os_random_bytes, KEY_BYTES};
use super::password_key::{
    derive_argon2id_key, derive_password_key, generate_salt, ARGON2ID_LANES, ARGON2ID_MEMORY_KIB,
    ARGON2ID_PASSES, PBKDF2_ITERATIONS,
};
use super::recovery_key::RecoveryKey;
use super::E2eeError;

const PBKDF2_SHA256: &str = "pbkdf2-sha256";
const ARGON2ID: &str = "argon2id";
const HKDF_SHA256: &str = "hkdf-sha256";

/// A vault's key material: the vault key wrapped once in the primary fields,
/// and possibly once more in the recovery fields.
///
/// What the primary wrapping is under depends on who wrote it. Self-hosted
/// sync wraps under the sync password with PBKDF2. A hosted vault from a
/// current client wraps under its recovery key, marked
/// `key_kdf: {"kdf": "hkdf-sha256"}`, and has no recovery fields. A hosted
/// vault from an earlier client wraps under a vault password with Argon2id,
/// with the recovery fields beside it when it has a recovery key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyMaterial {
    pub key_salt: String,
    pub key_kdf: KeyKdf,
    pub encrypted_vault_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_updated_at: Option<String>,
    /// The recovery envelope an earlier hosted client wrote beside its
    /// password envelope: the same vault key wrapped under a recovery key.
    /// All three fields are present together or not at all. Current clients
    /// read it and never write it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_key_salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_key_kdf: Option<RecoveryKdf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_encrypted_vault_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyKdf {
    pub kdf: String,
    /// PBKDF2 iterations, or Argon2id passes. HKDF has none, and its
    /// descriptor leaves the field out; PBKDF2 and Argon2id always have some,
    /// so what they put on the wire is unchanged by that.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub iterations: u32,
    /// The PBKDF2 hash. Argon2id has no hash to choose, so it omits this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_kib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallelism: Option<u32>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl KeyKdf {
    pub fn pbkdf2_sha256_default() -> Self {
        Self {
            kdf: PBKDF2_SHA256.to_owned(),
            iterations: PBKDF2_ITERATIONS,
            hash: Some("SHA-256".to_owned()),
            memory_kib: None,
            parallelism: None,
        }
    }

    /// What an earlier hosted client wrote for its vault-password envelope.
    /// Nothing writes it now; it describes legacy material.
    pub fn argon2id_default() -> Self {
        Self {
            kdf: ARGON2ID.to_owned(),
            iterations: ARGON2ID_PASSES,
            hash: None,
            memory_kib: Some(ARGON2ID_MEMORY_KIB),
            parallelism: Some(ARGON2ID_LANES),
        }
    }

    /// The recovery-key wrapping in the primary fields. Serializes as
    /// `{"kdf":"hkdf-sha256"}` and nothing else.
    pub fn hkdf_sha256() -> Self {
        Self {
            kdf: HKDF_SHA256.to_owned(),
            iterations: 0,
            hash: None,
            memory_kib: None,
            parallelism: None,
        }
    }
}

/// The recovery envelope's KDF descriptor. HKDF needs no parameters beyond its
/// name, because the recovery key is already uniformly random.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryKdf {
    pub kdf: String,
}

impl RecoveryKdf {
    pub fn hkdf_sha256_default() -> Self {
        Self {
            kdf: HKDF_SHA256.to_owned(),
        }
    }
}

pub fn generate_vault_key() -> [u8; KEY_BYTES] {
    os_random_bytes()
}

pub fn wrap_vault_key(password: &str) -> Result<([u8; KEY_BYTES], KeyMaterial), E2eeError> {
    let vault_key = generate_vault_key();
    let salt = generate_salt();
    let password_key = derive_password_key(password, &salt, PBKDF2_ITERATIONS);
    let encrypted = aes_gcm_encrypt(&password_key, &vault_key)?;
    Ok((
        vault_key,
        KeyMaterial {
            key_salt: hex::encode(salt),
            key_kdf: KeyKdf::pbkdf2_sha256_default(),
            encrypted_vault_key: hex::encode(encrypted),
            key_updated_at: None,
            recovery_key_salt: None,
            recovery_key_kdf: None,
            recovery_encrypted_vault_key: None,
        },
    ))
}

/// Wrap an existing vault key under a recovery key, in the primary fields:
/// a fresh salt, `key_kdf` `{"kdf":"hkdf-sha256"}`, no recovery fields. The
/// whole of a hosted vault's key material.
pub fn wrap_vault_key_with_recovery_key(
    vault_key: &[u8; KEY_BYTES],
    recovery_key: &RecoveryKey,
) -> Result<KeyMaterial, E2eeError> {
    let salt = generate_salt();
    let wrap_key = recovery_key.derive_wrap_key(&salt);
    let encrypted = aes_gcm_encrypt(&wrap_key, vault_key)?;
    Ok(KeyMaterial {
        key_salt: hex::encode(salt),
        key_kdf: KeyKdf::hkdf_sha256(),
        encrypted_vault_key: hex::encode(encrypted),
        key_updated_at: None,
        recovery_key_salt: None,
        recovery_key_kdf: None,
        recovery_encrypted_vault_key: None,
    })
}

impl KeyMaterial {
    /// Whether a recovery key can open this: the primary wrapping is under one,
    /// or an earlier client left a complete recovery envelope beside its
    /// password envelope.
    pub fn opens_with_recovery_key(&self) -> bool {
        !self.is_legacy_password_envelope() || self.recovery_envelope().is_some()
    }

    /// Whether the primary wrapping is under something other than a recovery
    /// key: in hosted sync, a vault password an earlier client chose.
    pub fn is_legacy_password_envelope(&self) -> bool {
        self.key_kdf.kdf != HKDF_SHA256
    }

    /// The recovery envelope moved into the primary fields byte for byte, with
    /// no recovery fields and no revision: what replaces a legacy password
    /// envelope. The recovery key that opened the envelope opens the result.
    /// `None` when there is no complete HKDF-SHA256 envelope to move.
    pub fn recovery_envelope_as_primary(&self) -> Option<KeyMaterial> {
        let (salt, kdf, encrypted) = self.recovery_envelope()?;
        if kdf.kdf != HKDF_SHA256 {
            return None;
        }
        Some(KeyMaterial {
            key_salt: salt.to_owned(),
            key_kdf: KeyKdf::hkdf_sha256(),
            encrypted_vault_key: encrypted.to_owned(),
            key_updated_at: None,
            recovery_key_salt: None,
            recovery_key_kdf: None,
            recovery_encrypted_vault_key: None,
        })
    }

    fn recovery_envelope(&self) -> Option<(&str, &RecoveryKdf, &str)> {
        Some((
            self.recovery_key_salt.as_deref()?,
            self.recovery_key_kdf.as_ref()?,
            self.recovery_encrypted_vault_key.as_deref()?,
        ))
    }
}

/// Unwrap the vault key with a recovery key: from the primary fields when they
/// are the recovery-key wrapping, otherwise from an earlier client's recovery
/// envelope.
pub fn unwrap_vault_key_with_recovery_key(
    recovery_key: &RecoveryKey,
    material: &KeyMaterial,
) -> Result<[u8; KEY_BYTES], E2eeError> {
    let (salt, encrypted) = if material.is_legacy_password_envelope() {
        let (salt, kdf, encrypted) = material
            .recovery_envelope()
            .ok_or(E2eeError::NoRecoveryEnvelope)?;
        if kdf.kdf != HKDF_SHA256 {
            return Err(E2eeError::UnsupportedKdf(kdf.kdf.clone()));
        }
        (salt, encrypted)
    } else {
        (
            material.key_salt.as_str(),
            material.encrypted_vault_key.as_str(),
        )
    };
    let wrap_key = recovery_key.derive_wrap_key(&hex::decode(salt)?);
    let raw = aes_gcm_decrypt(&wrap_key, &hex::decode(encrypted)?)
        .map_err(|_| E2eeError::BadRecoveryKey)?;
    if raw.len() != KEY_BYTES {
        return Err(E2eeError::BadRecoveryKey);
    }
    let mut vault_key = [0u8; KEY_BYTES];
    vault_key.copy_from_slice(&raw);
    Ok(vault_key)
}

/// Unwrap the vault key with a password: the self-hosted sync password
/// (PBKDF2), or the vault password of a hosted vault an earlier client made
/// (Argon2id). Nothing writes Argon2id material any more; it is read so that
/// what self-hosted sync accepts does not change.
pub fn unwrap_vault_key(
    password: &str,
    material: &KeyMaterial,
) -> Result<[u8; KEY_BYTES], E2eeError> {
    let kdf = &material.key_kdf;
    let salt = hex::decode(&material.key_salt)?;
    let encrypted = hex::decode(&material.encrypted_vault_key)?;
    let password_key = match kdf.kdf.as_str() {
        // A descriptor with no `iterations` failed to parse before the field
        // became optional for HKDF; it stays an error rather than one round.
        PBKDF2_SHA256 if kdf.iterations == 0 => {
            return Err(E2eeError::InvalidKdfParams(
                "PBKDF2 needs an iteration count".into(),
            ))
        }
        PBKDF2_SHA256 if kdf.hash.as_deref() == Some("SHA-256") => {
            derive_password_key(password, &salt, kdf.iterations)
        }
        ARGON2ID => derive_argon2id_key(
            password,
            &salt,
            kdf.memory_kib.unwrap_or(ARGON2ID_MEMORY_KIB),
            kdf.iterations,
            kdf.parallelism.unwrap_or(ARGON2ID_LANES),
        )?,
        _ => return Err(E2eeError::UnsupportedKdf(kdf.kdf.clone())),
    };
    let raw = aes_gcm_decrypt(&password_key, &encrypted).map_err(|_| E2eeError::BadPassword)?;
    if raw.len() != KEY_BYTES {
        return Err(E2eeError::BadPassword);
    }
    let mut vault_key = [0u8; KEY_BYTES];
    vault_key.copy_from_slice(&raw);
    Ok(vault_key)
}

#[cfg(test)]
mod tests;
