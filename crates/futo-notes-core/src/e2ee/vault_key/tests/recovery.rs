//! The recovery-key wrapping in the primary fields, and reading the recovery
//! envelope earlier hosted clients wrote.

use super::*;

#[test]
fn wrap_unwrap_with_recovery_key_round_trip() {
    let vault_key = generate_vault_key();
    let recovery_key = RecoveryKey::generate();
    let material = wrap_vault_key_with_recovery_key(&vault_key, &recovery_key).unwrap();
    assert_eq!(material.key_salt.len(), SALT_BYTES * 2);
    // IV + ciphertext + tag, hex.
    assert_eq!(material.encrypted_vault_key.len(), (12 + 32 + 16) * 2);
    assert_eq!(
        unwrap_vault_key_with_recovery_key(&recovery_key, &material).unwrap(),
        vault_key
    );
    assert!(!material.is_legacy_password_envelope());
    assert!(material.opens_with_recovery_key());
}

/// The exact JSON a current client PUTs: the KDF is `{"kdf":"hkdf-sha256"}`
/// and nothing else, and there are no recovery fields.
#[test]
fn recovery_primary_serializes_as_hkdf_sha256_only() {
    let material =
        wrap_vault_key_with_recovery_key(&generate_vault_key(), &RecoveryKey::generate()).unwrap();
    let json = serde_json::to_value(&material).unwrap();
    assert_eq!(json["key_kdf"], serde_json::json!({ "kdf": "hkdf-sha256" }));
    let fields: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        ["encrypted_vault_key", "key_kdf", "key_salt"],
        "{json}"
    );
    assert_eq!(
        serde_json::to_string(&KeyKdf::hkdf_sha256()).unwrap(),
        r#"{"kdf":"hkdf-sha256"}"#
    );
}

#[test]
fn recovery_primary_from_the_server_parses() {
    let raw = r#"{ "key": {
        "key_salt": "000102030405060708090a0b0c0d0e0f",
        "key_kdf": { "kdf": "hkdf-sha256" },
        "encrypted_vault_key": "00",
        "key_updated_at": "2026-12-07T10:00:00.123456789Z"
    } }"#;
    let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
    let material: KeyMaterial = serde_json::from_value(parsed["key"].clone()).unwrap();
    assert_eq!(material.key_kdf, KeyKdf::hkdf_sha256());
    assert!(!material.is_legacy_password_envelope());
}

#[test]
fn the_wrong_recovery_key_does_not_open_the_primary() {
    let vault_key = generate_vault_key();
    let material = wrap_vault_key_with_recovery_key(&vault_key, &RecoveryKey::generate()).unwrap();
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&RecoveryKey::generate(), &material),
        Err(E2eeError::BadRecoveryKey)
    ));
}

/// A v1 key and a v2 key never open each other's wrapping, even sharing
/// bytes: the HKDF label differs.
#[test]
fn a_wrapping_opens_only_with_its_own_key_version() {
    let vault_key = generate_vault_key();
    let v2 = RecoveryKey::from_bytes([7u8; 32]);
    let v1 = RecoveryKey::from_v1_bytes([7u8; 16]);
    let under_v2 = wrap_vault_key_with_recovery_key(&vault_key, &v2).unwrap();
    let under_v1 = wrap_vault_key_with_recovery_key(&vault_key, &v1).unwrap();
    assert_eq!(
        unwrap_vault_key_with_recovery_key(&v1, &under_v1).unwrap(),
        vault_key
    );
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&v1, &under_v2),
        Err(E2eeError::BadRecoveryKey)
    ));
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&v2, &under_v1),
        Err(E2eeError::BadRecoveryKey)
    ));
}

/// Known answer for the v2 wrapping, written outside this crate with Python
/// `cryptography` 46: HKDF-SHA256(ikm = the v2 key bytes 0x20..0x3f,
/// salt = 0x00..0x0f, info = `"futo-notes recovery envelope v2"`), then
/// AES-256-GCM with IV 0x33 × 12 over the vault key 0x5a × 32.
#[test]
fn unwraps_a_pinned_v2_recovery_primary() {
    let material = KeyMaterial {
        key_salt: "000102030405060708090a0b0c0d0e0f".to_owned(),
        key_kdf: KeyKdf::hkdf_sha256(),
        encrypted_vault_key: concat!(
            "333333333333333333333333",
            "6c1bc9a9ae24e61b8d5f62fc9033042c6124b64fcd390ac94472acf60b42e875",
            "0f1a87a6ed72c1d2f03c6746b7150ca1",
        )
        .to_owned(),
        key_updated_at: None,
        recovery_key_salt: None,
        recovery_key_kdf: None,
        recovery_encrypted_vault_key: None,
    };
    let typed = "40GJ-48S4-4MK2-EA19-58NJ-RB9E-5WR3-2CHK-6GTK-CDSR-74X3-PF1X-7RZG-A04G";
    let recovery_key = RecoveryKey::parse(typed).unwrap();
    assert_eq!(
        unwrap_vault_key_with_recovery_key(&recovery_key, &material).unwrap(),
        [0x5Au8; KEY_BYTES],
    );
}

/// A legacy vault's recovery envelope still opens with its v1 key, through the
/// same call that reads the primary of a current vault.
#[test]
fn unwrap_with_recovery_key_reads_a_legacy_envelope() {
    let material = pinned_legacy_material();
    assert!(material.is_legacy_password_envelope());
    assert!(material.opens_with_recovery_key());
    assert_eq!(
        unwrap_vault_key_with_recovery_key(&pinned_v1_recovery_key(), &material).unwrap(),
        [0x5Au8; KEY_BYTES],
    );
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&RecoveryKey::generate(), &material),
        Err(E2eeError::BadRecoveryKey)
    ));
}

/// The legacy move: the envelope's bytes go into the primary fields unchanged,
/// and the same v1 key opens them there.
#[test]
fn recovery_envelope_as_primary_moves_the_bytes_and_still_opens() {
    let mut legacy = pinned_legacy_material();
    legacy.key_updated_at = Some("2026-12-07T10:00:00Z".to_owned());
    let moved = legacy
        .recovery_envelope_as_primary()
        .expect("an envelope to move");

    assert_eq!(
        Some(moved.key_salt.as_str()),
        legacy.recovery_key_salt.as_deref()
    );
    assert_eq!(
        Some(moved.encrypted_vault_key.as_str()),
        legacy.recovery_encrypted_vault_key.as_deref()
    );
    assert_eq!(moved.key_kdf, KeyKdf::hkdf_sha256());
    assert_eq!(moved.key_updated_at, None);
    assert!(moved.recovery_key_salt.is_none());
    assert!(moved.recovery_key_kdf.is_none());
    assert!(moved.recovery_encrypted_vault_key.is_none());
    assert!(!moved.is_legacy_password_envelope());

    assert_eq!(
        unwrap_vault_key_with_recovery_key(&pinned_v1_recovery_key(), &moved).unwrap(),
        [0x5Au8; KEY_BYTES],
    );
}

#[test]
fn opens_with_recovery_key_is_false_for_a_bare_password_envelope() {
    let mut legacy = pinned_legacy_material();
    legacy.recovery_key_salt = None;
    legacy.recovery_key_kdf = None;
    legacy.recovery_encrypted_vault_key = None;
    assert!(legacy.is_legacy_password_envelope());
    assert!(!legacy.opens_with_recovery_key());
    assert!(legacy.recovery_envelope_as_primary().is_none());
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&pinned_v1_recovery_key(), &legacy),
        Err(E2eeError::NoRecoveryEnvelope)
    ));

    // Self-hosted material is a bare password envelope too.
    let (_, self_hosted) = wrap_vault_key("password").unwrap();
    assert!(!self_hosted.opens_with_recovery_key());
}

#[test]
fn a_legacy_envelope_under_an_unknown_kdf_is_not_moved_or_opened() {
    let mut legacy = pinned_legacy_material();
    legacy.recovery_key_kdf = Some(RecoveryKdf {
        kdf: "hkdf-sha512".to_owned(),
    });
    assert!(legacy.recovery_envelope_as_primary().is_none());
    assert!(matches!(
        unwrap_vault_key_with_recovery_key(&pinned_v1_recovery_key(), &legacy),
        Err(E2eeError::UnsupportedKdf(_))
    ));
}
