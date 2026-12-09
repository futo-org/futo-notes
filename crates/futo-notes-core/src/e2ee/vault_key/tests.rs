//! The password wrappings: self-hosted PBKDF2, and the Argon2id envelope
//! earlier hosted clients wrote. The recovery-key wrapping is in `recovery`.

use super::*;
use crate::e2ee::SALT_BYTES;
use crate::e2ee::{aes_gcm_decrypt, aes_gcm_encrypt, pack_note_v2, unpack_note};

mod recovery;

#[test]
fn wrap_unwrap_round_trip() {
    let (key, material) = wrap_vault_key("hunter2").unwrap();
    assert_eq!(material.key_kdf.kdf, "pbkdf2-sha256");
    assert_eq!(material.key_kdf.iterations, PBKDF2_ITERATIONS);
    assert_eq!(material.key_kdf.hash.as_deref(), Some("SHA-256"));
    assert_eq!(material.key_salt.len(), SALT_BYTES * 2);
    let recovered = unwrap_vault_key("hunter2", &material).unwrap();
    assert_eq!(recovered, key);
}

#[test]
fn unwrap_rejects_wrong_password() {
    let (_, material) = wrap_vault_key("right").unwrap();
    let error = unwrap_vault_key("wrong", &material).unwrap_err();
    assert!(matches!(error, E2eeError::BadPassword));
}

#[test]
fn unwrap_rejects_unsupported_kdf() {
    let (_, mut material) = wrap_vault_key("p").unwrap();
    material.key_kdf.kdf = "scrypt".to_owned();
    let error = unwrap_vault_key("p", &material).unwrap_err();
    assert!(matches!(error, E2eeError::UnsupportedKdf(_)));
}

/// A password never opens the recovery-key wrapping: it has no password KDF.
#[test]
fn unwrap_with_a_password_refuses_the_recovery_key_wrapping() {
    let material =
        wrap_vault_key_with_recovery_key(&generate_vault_key(), &RecoveryKey::generate()).unwrap();
    assert!(matches!(
        unwrap_vault_key("anything", &material),
        Err(E2eeError::UnsupportedKdf(kdf)) if kdf == "hkdf-sha256"
    ));
}

#[test]
fn key_material_serde_round_trip() {
    let (_, material) = wrap_vault_key("p").unwrap();
    let json = serde_json::to_string(&material).unwrap();
    let round_trip: KeyMaterial = serde_json::from_str(&json).unwrap();
    assert_eq!(material, round_trip);
    assert!(json.contains("\"key_salt\""));
    assert!(json.contains("\"key_kdf\""));
    assert!(json.contains("\"encrypted_vault_key\""));
    assert!(!json.contains("\"key_updated_at\""));
}

#[test]
fn key_material_serde_accepts_updated_at_from_server() {
    let raw = r#"{
        "key_salt": "00",
        "key_kdf": { "kdf": "pbkdf2-sha256", "iterations": 100000, "hash": "SHA-256" },
        "encrypted_vault_key": "00",
        "key_updated_at": "2026-05-13T00:00:00.000Z"
    }"#;
    let parsed: KeyMaterial = serde_json::from_str(raw).unwrap();
    assert_eq!(
        parsed.key_updated_at.as_deref(),
        Some("2026-05-13T00:00:00.000Z"),
    );
}

/// Golden bytes for the two password KDF descriptors and a whole self-hosted
/// key material. `iterations` became optional on the wire for the
/// recovery-key wrapping; PBKDF2 and Argon2id must still send it, exactly as
/// before, in the same field order.
#[test]
fn pbkdf2_and_argon2id_key_kdf_bytes_are_unchanged() {
    assert_eq!(
        serde_json::to_string(&KeyKdf::pbkdf2_sha256_default()).unwrap(),
        r#"{"kdf":"pbkdf2-sha256","iterations":100000,"hash":"SHA-256"}"#
    );
    assert_eq!(
        serde_json::to_string(&KeyKdf::argon2id_default()).unwrap(),
        r#"{"kdf":"argon2id","iterations":3,"memory_kib":65536,"parallelism":1}"#
    );
    assert_eq!(
        serde_json::to_string(&pinned_v1_pbkdf2_material()).unwrap(),
        concat!(
            r#"{"key_salt":"000102030405060708090a0b0c0d0e0f","#,
            r#""key_kdf":{"kdf":"pbkdf2-sha256","iterations":100000,"hash":"SHA-256"},"#,
            r#""encrypted_vault_key":"111111111111111111111111"#,
            "f056a52a90ab8bce7f7f5236a46dfed80328aee689288a576d7de71a97e9b7d6",
            r#"f087115d4a51fcbbec3e92833608d6ec"}"#,
        )
    );
}

/// Only the recovery-key wrapping's descriptor has no `iterations`. Password
/// material without it used to fail to parse; it now parses, and unlocking
/// with it is still refused rather than run as a single PBKDF2 round.
#[test]
fn password_material_without_iterations_is_still_refused() {
    let mut material = pinned_v1_pbkdf2_material();
    let mut kdf = serde_json::to_value(&material.key_kdf).unwrap();
    kdf.as_object_mut().unwrap().remove("iterations");
    material.key_kdf = serde_json::from_value(kdf).expect("parses");
    assert_eq!(material.key_kdf.iterations, 0);
    assert!(matches!(
        unwrap_vault_key("v1 vault password", &material),
        Err(E2eeError::InvalidKdfParams(_))
    ));
}

fn pinned_v1_pbkdf2_material() -> KeyMaterial {
    KeyMaterial {
        key_salt: "000102030405060708090a0b0c0d0e0f".to_owned(),
        key_kdf: KeyKdf {
            kdf: "pbkdf2-sha256".to_owned(),
            iterations: 100_000,
            hash: Some("SHA-256".to_owned()),
            memory_kib: None,
            parallelism: None,
        },
        encrypted_vault_key: concat!(
            "111111111111111111111111",
            "f056a52a90ab8bce7f7f5236a46dfed80328aee689288a576d7de71a97e9b7d6",
            "f087115d4a51fcbbec3e92833608d6ec",
        )
        .to_owned(),
        key_updated_at: None,
        recovery_key_salt: None,
        recovery_key_kdf: None,
        recovery_encrypted_vault_key: None,
    }
}

#[test]
fn unwraps_a_pinned_v1_pbkdf2_envelope() {
    // Written by hand from an independent PBKDF2-HMAC-SHA256 + AES-256-GCM
    // implementation (Python `hashlib` + `cryptography`), NOT by this crate,
    // so a later refactor cannot silently drop v1 compatibility.
    assert_eq!(
        unwrap_vault_key("v1 vault password", &pinned_v1_pbkdf2_material()).unwrap(),
        [0xA5u8; KEY_BYTES],
    );
}

#[test]
fn a_v1_envelope_json_without_recovery_fields_still_parses() {
    let raw = r#"{
        "key_salt": "000102030405060708090a0b0c0d0e0f",
        "key_kdf": { "kdf": "pbkdf2-sha256", "iterations": 100000, "hash": "SHA-256" },
        "encrypted_vault_key": "00"
    }"#;
    let parsed: KeyMaterial = serde_json::from_str(raw).unwrap();
    assert_eq!(parsed.key_kdf.hash.as_deref(), Some("SHA-256"));
    assert!(parsed.recovery_key_salt.is_none());
    assert!(parsed.recovery_key_kdf.is_none());
    assert!(parsed.recovery_encrypted_vault_key.is_none());
}

#[test]
fn explicit_null_recovery_fields_from_the_server_parse_as_absent() {
    let raw = r#"{
        "key_salt": "00",
        "key_kdf": { "kdf": "argon2id", "iterations": 3, "memory_kib": 65536, "parallelism": 1 },
        "encrypted_vault_key": "00",
        "recovery_key_salt": null,
        "recovery_key_kdf": null,
        "recovery_encrypted_vault_key": null
    }"#;
    let parsed: KeyMaterial = serde_json::from_str(raw).unwrap();
    assert_eq!(parsed.key_kdf.hash, None);
    assert!(parsed.recovery_key_salt.is_none());
}

#[test]
fn full_pipeline_round_trip() {
    let password = "correct horse battery staple";
    let (vault_key, material) = wrap_vault_key(password).unwrap();

    let frame = pack_note_v2("Inbox/today.md", "remember the milk");
    let ciphertext = aes_gcm_encrypt(&vault_key, &frame).unwrap();

    let recovered_key = unwrap_vault_key(password, &material).unwrap();
    let plaintext = aes_gcm_decrypt(&recovered_key, &ciphertext).unwrap();
    let note = unpack_note(&plaintext).unwrap();
    assert_eq!(note.path, "Inbox/today.md");
    assert_eq!(note.content, "remember the milk");
}

/// A hosted vault an earlier client made: an Argon2id password envelope and a
/// v1 recovery envelope, both written outside this crate — the password
/// envelope with OpenSSL 3.6 Argon2id (the app's 64 MiB / 3 passes / 1 lane)
/// plus Python `cryptography` AES-256-GCM, the recovery envelope with Python
/// HKDF-SHA256 (v1 label) plus AES-256-GCM. They stand for the hosted vaults
/// already on the server and must keep opening across dependency upgrades.
fn pinned_legacy_material() -> KeyMaterial {
    KeyMaterial {
        key_salt: "202122232425262728292a2b2c2d2e2f".to_owned(),
        key_kdf: KeyKdf::argon2id_default(),
        encrypted_vault_key: concat!(
            "313131313131313131313131",
            "967dd4e1597fbc713df874c1813e5588b51104a60eb3115b94335400b8969420",
            "d2df096070e33825f0f0b65295faf9dc",
        )
        .to_owned(),
        key_updated_at: None,
        recovery_key_salt: Some("000102030405060708090a0b0c0d0e0f".to_owned()),
        recovery_key_kdf: Some(RecoveryKdf::hkdf_sha256_default()),
        recovery_encrypted_vault_key: Some(
            concat!(
                "323232323232323232323232",
                "941a14411019e712bce77c5f9d1e9cf9c9f0c05e6ff6e937f6eee12ae4c52c78",
                "48c0394182917c12be3c07870d55aff0",
            )
            .to_owned(),
        ),
    }
}

/// The v1 recovery key the pinned legacy envelope was made with.
fn pinned_v1_recovery_key() -> RecoveryKey {
    RecoveryKey::from_v1_bytes(std::array::from_fn(|index| 0x10 + index as u8))
}

/// The kept Argon2id branch of `unwrap_vault_key`, tested directly: the
/// self-hosted unlock still accepts it.
#[test]
fn unwraps_a_pinned_argon2id_envelope() {
    assert_eq!(
        unwrap_vault_key("known-answer vault password", &pinned_legacy_material()).unwrap(),
        [0x5Au8; KEY_BYTES],
    );
    assert!(matches!(
        unwrap_vault_key("not the password", &pinned_legacy_material()),
        Err(E2eeError::BadPassword)
    ));
}

/// An encrypted v2 note blob written outside this crate (Python
/// `cryptography` AES-256-GCM over the v2 frame), as sync downloads it.
#[test]
fn decrypts_a_pinned_note_blob() {
    let blob = hex::decode(concat!(
        "343434343434343434343434",
        "6ce7362ae77af55fbfe8b88a01e389f0dcf65d298c64aa3518ab66e2fd198a9e",
        "7cc635aea60a13aa4a9800df20ed5242d6c65cbbef7e850599443aa7",
    ))
    .unwrap();
    let note = unpack_note(&aes_gcm_decrypt(&[0x5Au8; KEY_BYTES], &blob).unwrap()).unwrap();
    assert_eq!(note.path, "Inbox/known answer.md");
    assert_eq!(note.content, "café ☕️ body\n");
}
