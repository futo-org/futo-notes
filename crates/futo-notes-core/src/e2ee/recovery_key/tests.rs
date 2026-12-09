use super::*;
use crate::e2ee::E2eeError;

fn v1_key() -> RecoveryKey {
    RecoveryKey::from_v1_bytes(std::array::from_fn(|index| 0x10 + index as u8))
}

fn caught(typed: &str) -> bool {
    matches!(
        RecoveryKey::parse(typed),
        Err(E2eeError::RecoveryKeyCheck) | Err(E2eeError::RecoveryKeyFormat)
    )
}

/// Random keys plus the two edges of the number range, where padding and
/// carries behave differently.
fn v2_keys() -> Vec<RecoveryKey> {
    let mut keys: Vec<RecoveryKey> = (0..64).map(|_| RecoveryKey::generate()).collect();
    keys.push(RecoveryKey::from_bytes([0u8; RECOVERY_KEY_BYTES]));
    keys.push(RecoveryKey::from_bytes([0xFFu8; RECOVERY_KEY_BYTES]));
    keys
}

// ── v2: what every new key is ──

#[test]
fn generated_key_is_v2_and_formats_as_fourteen_groups_of_four() {
    let key = RecoveryKey::generate();
    assert_eq!(key.as_bytes().len(), RECOVERY_KEY_BYTES);
    let formatted = key.to_string();
    let groups: Vec<&str> = formatted.split('-').collect();
    assert_eq!(groups.len(), 14, "{formatted}");
    assert!(groups.iter().all(|group| group.len() == 4));
    assert_eq!(formatted.len(), 14 * 4 + 13);
    assert!(
        formatted
            .bytes()
            .all(|byte| byte == b'-' || ALPHABET.contains(&byte)),
        "a v2 key has nothing outside the 32-symbol alphabet: {formatted}"
    );
}

#[test]
fn generated_keys_carry_256_bits_and_differ() {
    assert_eq!(RECOVERY_KEY_BYTES * 8, 256);
    let first = RecoveryKey::generate();
    let second = RecoveryKey::generate();
    assert_ne!(first.as_bytes(), second.as_bytes());
}

#[test]
fn v2_format_parse_round_trip() {
    for key in v2_keys() {
        let parsed = RecoveryKey::parse(&key.to_string()).unwrap();
        assert_eq!(parsed.as_bytes(), key.as_bytes());
        assert_eq!(parsed, key, "a v2 key parsed back as another version");
    }
}

/// Known answer from an independent implementation of the layout documented
/// on [`V2_DATA_CHARS`]: a Python script written from that description, not
/// from this code (`int.from_bytes(key) << 4` as 52 base-32 digits, then the
/// same number mod 1048573 as 4 base-32 digits).
#[test]
fn v2_display_matches_an_independent_implementation() {
    let key = RecoveryKey::from_bytes(std::array::from_fn(|index| 0x20 + index as u8));
    assert_eq!(
        key.to_string(),
        "40GJ-48S4-4MK2-EA19-58NJ-RB9E-5WR3-2CHK-6GTK-CDSR-74X3-PF1X-7RZG-A04G"
    );
    assert_eq!(
        RecoveryKey::from_bytes([0u8; RECOVERY_KEY_BYTES]).to_string(),
        "0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000"
    );
    assert_eq!(
        RecoveryKey::from_bytes([0xFFu8; RECOVERY_KEY_BYTES]).to_string(),
        "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZG-GMY6"
    );
}

#[test]
fn v2_parse_accepts_lowercase_without_dashes_and_with_spaces() {
    let key = RecoveryKey::generate();
    let formatted = key.to_string();
    for variant in [
        formatted.to_lowercase(),
        formatted.replace('-', ""),
        formatted.replace('-', " "),
        format!("  {formatted}  "),
        formatted.replace('-', "\n"),
    ] {
        assert_eq!(
            RecoveryKey::parse(&variant).unwrap().as_bytes(),
            key.as_bytes(),
            "variant {variant} did not parse back to the same key",
        );
    }
}

#[test]
fn v2_parse_applies_crockford_letter_aliases() {
    // All zeros is all '0's, check digits included; the ones key has '1's.
    let zero = RecoveryKey::from_bytes([0u8; RECOVERY_KEY_BYTES]);
    let with_letter_o = zero.to_string().replace('0', "O");
    assert_eq!(RecoveryKey::parse(&with_letter_o).unwrap(), zero);

    let key = RecoveryKey::from_bytes(std::array::from_fn(|index| 0x20 + index as u8));
    let formatted = key.to_string();
    assert!(formatted.contains('1'));
    for alias in ["I", "L", "i", "l"] {
        assert_eq!(
            RecoveryKey::parse(&formatted.replace('1', alias)).unwrap(),
            key,
            "the alias {alias} for 1"
        );
    }
}

/// Every position, every other character of the alphabet: a single
/// substitution never yields a key, so it is reported as a typo (or as not a
/// key at all) and nothing is sent.
#[test]
fn v2_catches_every_single_character_substitution() {
    let mut tried = 0;
    for key in v2_keys() {
        let symbols: Vec<u8> = key.to_string().replace('-', "").into_bytes();
        assert_eq!(symbols.len(), 56);
        for position in 0..symbols.len() {
            for &replacement in ALPHABET.iter().chain(b"U*~$=") {
                if replacement == symbols[position] {
                    continue;
                }
                let mut typo = symbols.clone();
                typo[position] = replacement;
                let typo = String::from_utf8(typo).unwrap();
                assert!(
                    caught(&typo),
                    "substitution at {position} not caught: {typo}"
                );
                tried += 1;
            }
        }
    }
    assert!(tried > 66 * 56 * 30);
}

/// Every adjacent pair, including the last data character with the first
/// check character: swapping two different characters is always caught.
#[test]
fn v2_catches_every_adjacent_transposition() {
    let mut tried = 0;
    for _ in 0..16 {
        for key in v2_keys() {
            let symbols: Vec<u8> = key.to_string().replace('-', "").into_bytes();
            for position in 0..symbols.len() - 1 {
                if symbols[position] == symbols[position + 1] {
                    continue;
                }
                let mut swapped = symbols.clone();
                swapped.swap(position, position + 1);
                let swapped = String::from_utf8(swapped).unwrap();
                assert!(
                    caught(&swapped),
                    "transposition at {position} not caught: {swapped}"
                );
                tried += 1;
            }
        }
    }
    assert!(tried > 16 * 64 * 50);
}

#[test]
fn v2_parse_rejects_padding_bits_that_are_not_zero() {
    // The last data character carries 4 padding bits, so only its top bit is
    // key. '1' sets a padding bit; re-checksumming cannot make that valid.
    let zero = RecoveryKey::from_bytes([0u8; RECOVERY_KEY_BYTES]).to_string();
    let mut symbols: Vec<u8> = zero.replace('-', "").into_bytes();
    symbols[51] = b'1';
    let data = symbol_values(&symbols[..52]).unwrap();
    let check = v2_check(&data);
    for place in 0..4 {
        symbols[52 + place] = ALPHABET[((check >> (5 * (3 - place))) & 31) as usize];
    }
    assert!(matches!(
        RecoveryKey::parse(std::str::from_utf8(&symbols).unwrap()),
        Err(E2eeError::RecoveryKeyFormat)
    ));
}

#[test]
fn parse_rejects_lengths_that_are_neither_version() {
    let v2 = RecoveryKey::generate().to_string().replace('-', "");
    let v1 = v1_key().to_string().replace('-', "");
    for variant in [
        v2[..55].to_owned(),
        format!("{v2}0"),
        v1[..27].to_owned(),
        format!("{v1}0"),
        String::new(),
    ] {
        assert!(matches!(
            RecoveryKey::parse(&variant),
            Err(E2eeError::RecoveryKeyFormat)
        ));
    }
}

#[test]
fn parse_rejects_characters_outside_the_alphabet() {
    for formatted in [RecoveryKey::generate().to_string(), v1_key().to_string()] {
        for bad in ['U', '?', '*'] {
            let mut chars: Vec<char> = formatted.chars().collect();
            chars[0] = bad;
            let typed: String = chars.into_iter().collect();
            assert!(matches!(
                RecoveryKey::parse(&typed),
                Err(E2eeError::RecoveryKeyFormat)
            ));
        }
    }
}

#[test]
fn debug_does_not_leak_either_version() {
    for key in [RecoveryKey::generate(), v1_key()] {
        let debug = format!("{key:?}");
        assert!(!debug.contains(&key.to_string()));
        assert!(!debug.contains(&hex::encode(key.as_bytes())));
    }
}

#[test]
fn wrap_key_is_salt_dependent_and_deterministic() {
    let key = RecoveryKey::generate();
    let salt = [9u8; 16];
    assert_eq!(key.derive_wrap_key(&salt), key.derive_wrap_key(&salt));
    assert_ne!(key.derive_wrap_key(&salt), key.derive_wrap_key(&[8u8; 16]));
    assert_ne!(
        key.derive_wrap_key(&salt),
        RecoveryKey::generate().derive_wrap_key(&salt),
    );
}

/// Known answers from an independent HKDF-SHA256 (Python `cryptography` 46):
/// ikm = the 32 key bytes 0x20..0x3f, salt = 0x00..0x0f, info
/// `"futo-notes recovery envelope v2"`. The second value is the same input
/// under the v1 label, which a v2 key must never use.
#[test]
fn v2_wrap_key_matches_an_independent_implementation() {
    let key = RecoveryKey::from_bytes(std::array::from_fn(|index| 0x20 + index as u8));
    let salt: Vec<u8> = (0u8..16).collect();
    let wrap = hex::encode(key.derive_wrap_key(&salt));
    assert_eq!(
        wrap,
        "5fb37bdbebecd331d801f7b5d919504bfba6c2bd7d45ac90e9a66d32d51f6eef"
    );
    assert_ne!(
        wrap,
        "d748c06470c2eeb5304f230e64299a75b304731666bb404ec0fbabaf5163dffc"
    );
}

// ── v1: what earlier builds handed out, still accepted ──

#[test]
fn a_v1_key_formats_as_seven_groups_of_four() {
    let formatted = v1_key().to_string();
    let groups: Vec<&str> = formatted.split('-').collect();
    assert_eq!(groups.len(), 7);
    assert!(groups.iter().all(|group| group.len() == 4));
    assert_eq!(formatted.len(), 34);
}

/// Known answers from an independent implementation of the v1 layout
/// (Python: `int.from_bytes(key) << 7` as 27 base-32 digits, then
/// `int.from_bytes(key) % 37` in Crockford's check alphabet). This code before
/// v2 existed produced the same strings, so every v1 key already handed out
/// still parses.
#[test]
fn v1_display_matches_an_independent_implementation() {
    assert_eq!(v1_key().to_string(), "208H-44RM-2MB1-E60S-38DH-R78Y-3W0T");
    assert_eq!(
        RecoveryKey::from_v1_bytes([0xFF; V1_RECOVERY_KEY_BYTES]).to_string(),
        "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZW0*"
    );
}

#[test]
fn v1_format_parse_round_trip() {
    for _ in 0..64 {
        let key = RecoveryKey::from_v1_bytes(os_random_bytes());
        let parsed = RecoveryKey::parse(&key.to_string()).unwrap();
        assert_eq!(parsed, key, "a v1 key parsed back as another version");
    }
}

#[test]
fn v1_parse_accepts_lowercase_without_dashes_and_with_spaces() {
    let key = v1_key();
    let formatted = key.to_string();
    for variant in [
        formatted.to_lowercase(),
        formatted.replace('-', ""),
        formatted.replace('-', " "),
        format!("  {formatted}  "),
    ] {
        assert_eq!(RecoveryKey::parse(&variant).unwrap(), key, "{variant}");
    }
}

#[test]
fn v1_parse_applies_crockford_letter_aliases() {
    let key = RecoveryKey::from_v1_bytes([0u8; V1_RECOVERY_KEY_BYTES]);
    let with_letter_o = key.to_string().replace('0', "O");
    assert_ne!(with_letter_o, key.to_string());
    assert_eq!(RecoveryKey::parse(&with_letter_o).unwrap(), key);
}

#[test]
fn v1_parse_rejects_a_wrong_check_character_distinctly() {
    let mut chars: Vec<char> = v1_key().to_string().chars().collect();
    let last = chars.len() - 1;
    chars[last] = if chars[last] == 'Z' { 'Y' } else { 'Z' };
    let typo: String = chars.into_iter().collect();
    assert!(matches!(
        RecoveryKey::parse(&typo),
        Err(E2eeError::RecoveryKeyCheck)
    ));
}

#[test]
fn v1_catches_every_single_character_substitution_and_adjacent_transposition() {
    for _ in 0..64 {
        let key = RecoveryKey::from_v1_bytes(os_random_bytes());
        let symbols: Vec<u8> = key.to_string().replace('-', "").into_bytes();
        for position in 0..symbols.len() {
            for &replacement in V1_CHECK_ALPHABET {
                if replacement == symbols[position] {
                    continue;
                }
                let mut typo = symbols.clone();
                typo[position] = replacement;
                assert!(caught(std::str::from_utf8(&typo).unwrap()));
            }
            if position + 1 < symbols.len() && symbols[position] != symbols[position + 1] {
                let mut swapped = symbols.clone();
                swapped.swap(position, position + 1);
                assert!(caught(std::str::from_utf8(&swapped).unwrap()));
            }
        }
    }
}

/// Known answer from an independent HKDF-SHA256 (Python `cryptography` 46).
/// Recovery envelopes already on the server open only while this derivation
/// is byte-identical.
#[test]
fn v1_wrap_key_matches_an_independent_implementation() {
    let salt: Vec<u8> = (0u8..16).collect();
    assert_eq!(
        hex::encode(v1_key().derive_wrap_key(&salt)),
        "920d7859588ddf414d64201c2f48a3ab387506b450a8aad2556cab292c80654e",
    );
}
