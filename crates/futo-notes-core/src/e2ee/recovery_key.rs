use std::fmt;

use hkdf::Hkdf;
use sha2::Sha256;

use super::cipher::{os_random_bytes, KEY_BYTES};
use super::E2eeError;

/// What [`RecoveryKey::generate`] makes: 256 bits, the size of the vault key
/// it wraps. With no vault password, the recovery-key wrapping is the only
/// copy of the vault key the server holds, so it must not be the weaker of
/// the two.
pub const RECOVERY_KEY_BYTES: usize = 32;
/// The 128-bit keys earlier builds handed out (ADR 0003). Never generated
/// again, but they still parse and still open the envelopes made with them.
pub const V1_RECOVERY_KEY_BYTES: usize = 16;

/// Crockford base32: the digits and the uppercase letters, minus I, L, O and U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const GROUP_SIZE: usize = 4;

/// **v1**: 7 groups of 4 is 28 characters, 27 of Crockford base32 plus one
/// check character. 27 characters hold 135 bits, so the 128-bit key is written
/// most-significant-bit first and padded with 7 zero bits — the same trailing
/// zero padding any base32 encoder uses, just seven bits instead of two.
///
/// The check character is the key, as a big-endian `u128`, mod 37, written in
/// Crockford's check alphabet. 37 is prime, which is what makes it catch every
/// single-character error and every transposition of two adjacent characters.
const V1_DATA_CHARS: usize = 27;
const V1_PAD_BITS: u32 = 7;
const V1_CHECK_ALPHABET: &[u8; 37] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ*~$=U";
const V1_CHECK_MODULUS: u128 = 37;

/// **v2**: 14 groups of 4 is 56 characters, all of them from the 32-symbol
/// alphabet: 52 data characters, then 4 check characters.
///
/// - Data: the 32 key bytes as one big-endian number followed by 4 zero
///   padding bits (256 + 4 = 260 = 52 × 5), most significant digit first.
/// - Check: that 52-digit base-32 number, padding included, mod
///   [`V2_CHECK_PRIME`], written as 4 base-32 digits, most significant first.
///
/// Why a prime just under 2^20 rather than v1's mod 37: four characters from
/// Crockford's 37-symbol check alphabet would put one of `* ~ $ = U` in
/// almost half of all keys, which is miserable to type on a phone. The prime
/// fits in the 20 bits four ordinary characters carry and keeps both of v1's
/// guarantees, by the same argument:
///
/// - One changed data character changes the number by `d × 32^k` with
///   `0 < |d| < 32`. A prime larger than 31 divides neither factor.
/// - Swapping two adjacent, different data characters `a, b` changes it by
///   `(a − b) × 31 × 32^k`. Same argument.
/// - A changed or swapped check character changes the check digits' value,
///   and only one value is right.
/// - Swapping the last data character `d` with the first check character `e`
///   moves the data by `e − d` and the check by `(d − e) × 32^3`, so the two
///   then disagree by `(d − e)(32^3 + 1)` mod p. `32^3 + 1 = 3^2 × 11 × 331`,
///   none of which is p.
///
/// The tests try every one of those cases on real keys.
const V2_DATA_CHARS: usize = 52;
const V2_CHECK_CHARS: usize = 4;
const V2_PAD_BITS: u32 = 4;
/// The largest prime below 2^20.
const V2_CHECK_PRIME: u64 = 1_048_573;

const V1_ENVELOPE_INFO: &[u8] = b"futo-notes recovery envelope v1";
const V2_ENVELOPE_INFO: &[u8] = b"futo-notes recovery envelope v2";

/// A recovery key: one of the two doors into a hosted vault, the other being
/// an already-unlocked device.
///
/// Which version it is follows from its length, typed or generated, and
/// decides the HKDF label its wrap key is derived under. Nothing about the
/// version is stored with the envelope.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(Bytes);

#[derive(Clone, PartialEq, Eq)]
enum Bytes {
    V1([u8; V1_RECOVERY_KEY_BYTES]),
    V2([u8; RECOVERY_KEY_BYTES]),
}

impl RecoveryKey {
    /// A new v2 key. Only v2 keys are ever generated.
    pub fn generate() -> Self {
        Self(Bytes::V2(os_random_bytes()))
    }

    pub fn from_bytes(bytes: [u8; RECOVERY_KEY_BYTES]) -> Self {
        Self(Bytes::V2(bytes))
    }

    /// A key an earlier build handed out.
    pub fn from_v1_bytes(bytes: [u8; V1_RECOVERY_KEY_BYTES]) -> Self {
        Self(Bytes::V1(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            Bytes::V1(bytes) => bytes,
            Bytes::V2(bytes) => bytes,
        }
    }

    /// Parse what a person typed: case-insensitive, with or without the dashes,
    /// tolerant of whitespace, and applying Crockford's O→0 and I/L→1 aliases.
    /// Either format, told apart by how many characters are left. A mistyped
    /// character is caught here, before any network call or decrypt attempt.
    pub fn parse(input: &str) -> Result<Self, E2eeError> {
        let normalized: Vec<u8> = input
            .bytes()
            .filter(|byte| *byte != b'-' && !byte.is_ascii_whitespace())
            .map(|byte| match byte.to_ascii_uppercase() {
                b'O' => b'0',
                b'I' | b'L' => b'1',
                other => other,
            })
            .collect();
        match normalized.len() {
            length if length == V1_DATA_CHARS + 1 => parse_v1(&normalized),
            length if length == V2_DATA_CHARS + V2_CHECK_CHARS => parse_v2(&normalized),
            _ => Err(E2eeError::RecoveryKeyFormat),
        }
    }

    /// The AES key this recovery key wraps the vault key under. HKDF-SHA256 is
    /// enough because the input is already uniformly random — 128 bits for v1,
    /// 256 for v2 — and each version derives under its own `info` label.
    pub fn derive_wrap_key(&self, salt: &[u8]) -> [u8; KEY_BYTES] {
        let info = match self.0 {
            Bytes::V1(_) => V1_ENVELOPE_INFO,
            Bytes::V2(_) => V2_ENVELOPE_INFO,
        };
        let mut out = [0u8; KEY_BYTES];
        Hkdf::<Sha256>::new(Some(salt), self.as_bytes())
            .expand(info, &mut out)
            .expect("HKDF-SHA256 never errors for a 32-byte output");
        out
    }
}

fn parse_v1(normalized: &[u8]) -> Result<RecoveryKey, E2eeError> {
    let digits = symbol_values(&normalized[..V1_DATA_CHARS])?;
    let bytes: [u8; V1_RECOVERY_KEY_BYTES] = from_base32(&digits, V1_PAD_BITS)?
        .try_into()
        .expect("27 symbols less 7 padding bits are 16 bytes");
    let typed_check = V1_CHECK_ALPHABET
        .iter()
        .position(|candidate| *candidate == normalized[V1_DATA_CHARS])
        .ok_or(E2eeError::RecoveryKeyFormat)?;
    if typed_check as u128 != v1_check(&bytes) {
        return Err(E2eeError::RecoveryKeyCheck);
    }
    Ok(RecoveryKey(Bytes::V1(bytes)))
}

fn parse_v2(normalized: &[u8]) -> Result<RecoveryKey, E2eeError> {
    let digits = symbol_values(normalized)?;
    let (data, check) = digits.split_at(V2_DATA_CHARS);
    let bytes: [u8; RECOVERY_KEY_BYTES] = from_base32(data, V2_PAD_BITS)?
        .try_into()
        .expect("52 symbols less 4 padding bits are 32 bytes");
    let typed_check = check
        .iter()
        .fold(0u64, |value, digit| value * 32 + u64::from(*digit));
    if typed_check != v2_check(data) {
        return Err(E2eeError::RecoveryKeyCheck);
    }
    Ok(RecoveryKey(Bytes::V2(bytes)))
}

/// Each character's value in the 32-symbol alphabet.
fn symbol_values(symbols: &[u8]) -> Result<Vec<u8>, E2eeError> {
    symbols
        .iter()
        .map(|symbol| {
            ALPHABET
                .iter()
                .position(|candidate| candidate == symbol)
                .map(|value| value as u8)
                .ok_or(E2eeError::RecoveryKeyFormat)
        })
        .collect()
}

/// Base-32 digits back to bytes, refusing padding bits that are not zero:
/// the formatter never writes them, so a key that has them was mistyped.
fn from_base32(digits: &[u8], pad_bits: u32) -> Result<Vec<u8>, E2eeError> {
    let mut bytes = Vec::with_capacity(digits.len() * 5 / 8);
    let mut accumulator: u32 = 0;
    let mut bits: u32 = 0;
    for digit in digits {
        accumulator = (accumulator << 5) | u32::from(*digit);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((accumulator >> bits) as u8);
            accumulator &= (1 << bits) - 1;
        }
    }
    debug_assert_eq!(bits, pad_bits);
    if accumulator != 0 {
        return Err(E2eeError::RecoveryKeyFormat);
    }
    Ok(bytes)
}

/// Bytes to base-32 digits, most significant bit first, with `pad_bits` zero
/// bits appended so the last digit is whole.
fn to_base32(bytes: &[u8], pad_bits: u32) -> Vec<u8> {
    let mut digits = Vec::with_capacity((bytes.len() * 8 + pad_bits as usize) / 5);
    let mut accumulator: u32 = 0;
    let mut bits: u32 = 0;
    for byte in bytes {
        accumulator = (accumulator << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            digits.push(((accumulator >> bits) & 31) as u8);
        }
        accumulator &= (1 << bits) - 1;
    }
    accumulator <<= pad_bits;
    bits += pad_bits;
    while bits >= 5 {
        bits -= 5;
        digits.push(((accumulator >> bits) & 31) as u8);
    }
    debug_assert_eq!(bits, 0);
    digits
}

fn v1_check(bytes: &[u8; V1_RECOVERY_KEY_BYTES]) -> u128 {
    u128::from_be_bytes(*bytes) % V1_CHECK_MODULUS
}

/// The data digits as one base-32 number, mod the prime, by Horner's rule.
fn v2_check(data: &[u8]) -> u64 {
    data.iter().fold(0u64, |value, digit| {
        (value * 32 + u64::from(*digit)) % V2_CHECK_PRIME
    })
}

impl fmt::Display for RecoveryKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let symbols: Vec<u8> = match &self.0 {
            Bytes::V1(bytes) => {
                let mut symbols: Vec<u8> = to_base32(bytes, V1_PAD_BITS)
                    .into_iter()
                    .map(|digit| ALPHABET[digit as usize])
                    .collect();
                debug_assert_eq!(symbols.len(), V1_DATA_CHARS);
                symbols.push(V1_CHECK_ALPHABET[v1_check(bytes) as usize]);
                symbols
            }
            Bytes::V2(bytes) => {
                let data = to_base32(bytes, V2_PAD_BITS);
                debug_assert_eq!(data.len(), V2_DATA_CHARS);
                let check = v2_check(&data);
                let check_digits = (0..V2_CHECK_CHARS)
                    .rev()
                    .map(|place| ((check >> (5 * place)) & 31) as u8);
                data.iter()
                    .copied()
                    .chain(check_digits)
                    .map(|digit| ALPHABET[digit as usize])
                    .collect()
            }
        };
        for (group, chunk) in symbols.chunks(GROUP_SIZE).enumerate() {
            if group > 0 {
                formatter.write_str("-")?;
            }
            formatter.write_str(std::str::from_utf8(chunk).expect("ASCII alphabet"))?;
        }
        Ok(())
    }
}

/// Redacted on purpose: a recovery key printed into a log or a panic message is
/// a vault handed over.
impl fmt::Debug for RecoveryKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecoveryKey(<redacted>)")
    }
}

#[cfg(test)]
mod tests;
