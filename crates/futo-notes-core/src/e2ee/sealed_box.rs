use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use super::cipher::{
    aes_gcm_decrypt, aes_gcm_encrypt, os_random_bytes, IV_BYTES, KEY_BYTES, TAG_BYTES,
};
use super::E2eeError;

pub const PAIRING_KEY_BYTES: usize = 32;

/// The second secret a pairing code carries, beside the public key. It reaches
/// the other device only through its camera, never the network, so a recording
/// of the relay or of the traffic to it does not hold it. That is what keeps a
/// recorded pairing closed even to someone who later breaks X25519 (a large
/// quantum computer could): the box key needs this as well as the X25519
/// shared secret.
pub const PAIRING_CODE_SECRET_BYTES: usize = 32;

/// Binds the derived key to this use and this version, so a shared secret can
/// never be reused for anything else. v2 added the code secret.
const PAIRING_INFO: &[u8] = b"futo-notes pairing v2";

/// The one-time X25519 keypair a device about to be paired puts in its QR code.
/// The already-unlocked device seals the vault key to `public`; only the holder
/// of `secret` can open it.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingKeyPair {
    pub secret: [u8; PAIRING_KEY_BYTES],
    pub public: [u8; PAIRING_KEY_BYTES],
}

impl PairingKeyPair {
    pub fn generate() -> Self {
        Self::from_secret(os_random_bytes())
    }

    pub fn from_secret(secret: [u8; PAIRING_KEY_BYTES]) -> Self {
        let public = PublicKey::from(&StaticSecret::from(secret)).to_bytes();
        Self { secret, public }
    }
}

pub fn generate_pairing_code_secret() -> [u8; PAIRING_CODE_SECRET_BYTES] {
    os_random_bytes()
}

/// Redacted on purpose: the secret half must never reach a log.
impl std::fmt::Debug for PairingKeyPair {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairingKeyPair")
            .field("public", &hex::encode(self.public))
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Seal a 32-byte vault key to a pairing code, sealed-box style: a fresh
/// ephemeral keypair per call, an HKDF-SHA256 key over the X25519 shared secret
/// and the code secret, bound to both public keys, and the crate's AES-256-GCM.
/// The output is the ephemeral public key followed by that ciphertext.
pub fn seal_vault_key(
    recipient_public: &[u8; PAIRING_KEY_BYTES],
    code_secret: &[u8; PAIRING_CODE_SECRET_BYTES],
    vault_key: &[u8; KEY_BYTES],
) -> Result<Vec<u8>, E2eeError> {
    let ephemeral = PairingKeyPair::generate();
    let key = sealed_box_key(
        &ephemeral.secret,
        recipient_public,
        code_secret,
        &ephemeral.public,
        recipient_public,
    )?;
    let ciphertext = aes_gcm_encrypt(&key, vault_key)?;
    let mut sealed = Vec::with_capacity(PAIRING_KEY_BYTES + ciphertext.len());
    sealed.extend_from_slice(&ephemeral.public);
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

/// Open a sealed vault key with the pairing secret and the code secret. Any
/// other secret, or a tampered box, fails to decrypt.
pub fn open_sealed_vault_key(
    secret: &[u8; PAIRING_KEY_BYTES],
    code_secret: &[u8; PAIRING_CODE_SECRET_BYTES],
    sealed: &[u8],
) -> Result<[u8; KEY_BYTES], E2eeError> {
    if sealed.len() < PAIRING_KEY_BYTES + IV_BYTES + TAG_BYTES {
        return Err(E2eeError::SealedBoxTooShort);
    }
    let (prefix, ciphertext) = sealed.split_at(PAIRING_KEY_BYTES);
    let mut ephemeral_public = [0u8; PAIRING_KEY_BYTES];
    ephemeral_public.copy_from_slice(prefix);
    let recipient_public = PairingKeyPair::from_secret(*secret).public;
    let key = sealed_box_key(
        secret,
        &ephemeral_public,
        code_secret,
        &ephemeral_public,
        &recipient_public,
    )?;
    let raw = aes_gcm_decrypt(&key, ciphertext)?;
    if raw.len() != KEY_BYTES {
        return Err(E2eeError::Decrypt);
    }
    let mut vault_key = [0u8; KEY_BYTES];
    vault_key.copy_from_slice(&raw);
    Ok(vault_key)
}

/// X25519 plus HKDF-SHA256. The HKDF input is the X25519 shared secret followed
/// by the code secret, the same concatenation hybrid TLS 1.3 uses, so the key
/// stays secret while either one does. Both public keys go into the HKDF info,
/// so the key is bound to the pair of devices and a box cannot be replayed as
/// one sealed to somebody else.
fn sealed_box_key(
    our_secret: &[u8; PAIRING_KEY_BYTES],
    their_public: &[u8; PAIRING_KEY_BYTES],
    code_secret: &[u8; PAIRING_CODE_SECRET_BYTES],
    ephemeral_public: &[u8; PAIRING_KEY_BYTES],
    recipient_public: &[u8; PAIRING_KEY_BYTES],
) -> Result<[u8; KEY_BYTES], E2eeError> {
    let shared = StaticSecret::from(*our_secret).diffie_hellman(&PublicKey::from(*their_public));
    // A low-order public key makes every secret agree on the same all-zero
    // shared secret, which would let anyone open the box.
    if !shared.was_contributory() {
        return Err(E2eeError::SealedBoxWeakKey);
    }
    let mut info = Vec::with_capacity(PAIRING_INFO.len() + 2 * PAIRING_KEY_BYTES);
    info.extend_from_slice(PAIRING_INFO);
    info.extend_from_slice(ephemeral_public);
    info.extend_from_slice(recipient_public);
    let mut input = [0u8; PAIRING_KEY_BYTES + PAIRING_CODE_SECRET_BYTES];
    input[..PAIRING_KEY_BYTES].copy_from_slice(shared.as_bytes());
    input[PAIRING_KEY_BYTES..].copy_from_slice(code_secret);
    let mut out = [0u8; KEY_BYTES];
    Hkdf::<Sha256>::new(None, &input)
        .expand(&info, &mut out)
        .expect("HKDF-SHA256 never errors for a 32-byte output");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::e2ee::{generate_vault_key, E2eeError, IV_BYTES, TAG_BYTES};

    fn seal(recipient: &PairingKeyPair, code: &[u8; PAIRING_CODE_SECRET_BYTES]) -> Vec<u8> {
        seal_vault_key(&recipient.public, code, &generate_vault_key()).unwrap()
    }

    #[test]
    fn seal_open_round_trip() {
        let recipient = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let vault_key = generate_vault_key();
        let sealed = seal_vault_key(&recipient.public, &code, &vault_key).unwrap();
        assert_eq!(
            open_sealed_vault_key(&recipient.secret, &code, &sealed).unwrap(),
            vault_key,
        );
    }

    #[test]
    fn sealed_output_is_the_ephemeral_public_key_plus_the_ciphertext() {
        let recipient = PairingKeyPair::generate();
        let sealed = seal(&recipient, &generate_pairing_code_secret());
        assert_eq!(
            sealed.len(),
            PAIRING_KEY_BYTES + IV_BYTES + KEY_BYTES + TAG_BYTES,
        );
        assert_ne!(&sealed[..PAIRING_KEY_BYTES], &recipient.public[..]);
    }

    #[test]
    fn sealing_twice_never_repeats_a_ciphertext() {
        let recipient = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let vault_key = generate_vault_key();
        let first = seal_vault_key(&recipient.public, &code, &vault_key).unwrap();
        let second = seal_vault_key(&recipient.public, &code, &vault_key).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn open_rejects_the_wrong_secret_key() {
        let recipient = PairingKeyPair::generate();
        let impostor = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let sealed = seal(&recipient, &code);
        assert!(matches!(
            open_sealed_vault_key(&impostor.secret, &code, &sealed),
            Err(E2eeError::Decrypt),
        ));
    }

    /// The point of the code secret: someone who has the box and the X25519
    /// secret, but not the code secret, still cannot open it.
    #[test]
    fn open_rejects_the_wrong_code_secret() {
        let recipient = PairingKeyPair::generate();
        let sealed = seal(&recipient, &generate_pairing_code_secret());
        assert!(matches!(
            open_sealed_vault_key(&recipient.secret, &generate_pairing_code_secret(), &sealed),
            Err(E2eeError::Decrypt),
        ));
    }

    #[test]
    fn open_rejects_a_tampered_ephemeral_public_key() {
        let recipient = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let mut sealed = seal(&recipient, &code);
        sealed[0] ^= 1;
        assert!(matches!(
            open_sealed_vault_key(&recipient.secret, &code, &sealed),
            Err(E2eeError::Decrypt) | Err(E2eeError::SealedBoxWeakKey),
        ));
    }

    #[test]
    fn open_rejects_a_tampered_ciphertext() {
        let recipient = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let mut sealed = seal(&recipient, &code);
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(matches!(
            open_sealed_vault_key(&recipient.secret, &code, &sealed),
            Err(E2eeError::Decrypt),
        ));
    }

    #[test]
    fn open_rejects_a_truncated_box() {
        let recipient = PairingKeyPair::generate();
        let code = generate_pairing_code_secret();
        let sealed = seal(&recipient, &code);
        assert!(matches!(
            open_sealed_vault_key(&recipient.secret, &code, &sealed[..sealed.len() - 1]),
            Err(E2eeError::Decrypt),
        ));
        assert!(matches!(
            open_sealed_vault_key(&recipient.secret, &code, &sealed[..PAIRING_KEY_BYTES]),
            Err(E2eeError::SealedBoxTooShort),
        ));
    }

    #[test]
    fn seal_rejects_a_low_order_public_key() {
        // A pairing code carrying a low-order point would make the sealed box
        // openable by anyone, because every secret derives the same all-zero
        // shared secret from it.
        let low_order = [0u8; PAIRING_KEY_BYTES];
        assert!(matches!(
            seal_vault_key(
                &low_order,
                &generate_pairing_code_secret(),
                &generate_vault_key()
            ),
            Err(E2eeError::SealedBoxWeakKey),
        ));
    }

    #[test]
    fn generated_pairs_are_unique_and_agree_on_the_public_key() {
        let first = PairingKeyPair::generate();
        let second = PairingKeyPair::generate();
        assert_ne!(first.secret, second.secret);
        assert_ne!(first.public, second.public);
        assert_eq!(
            PairingKeyPair::from_secret(first.secret).public,
            first.public
        );
    }

    #[test]
    fn debug_does_not_leak_the_secret() {
        let pair = PairingKeyPair::generate();
        let debug = format!("{pair:?}");
        assert!(!debug.contains(&hex::encode(pair.secret)));
    }

    // RFC 7748 §6.1 X25519 test vectors (Alice and Bob).
    const RFC7748_ALICE_SECRET: &str =
        "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a";
    const RFC7748_ALICE_PUBLIC: &str =
        "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a";
    const RFC7748_BOB_SECRET: &str =
        "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb";
    const RFC7748_BOB_PUBLIC: &str =
        "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f";

    fn key32(hex_str: &str) -> [u8; PAIRING_KEY_BYTES] {
        hex::decode(hex_str).unwrap().try_into().unwrap()
    }

    /// Bytes 0x00 through 0x1f.
    fn pinned_code_secret() -> [u8; PAIRING_CODE_SECRET_BYTES] {
        std::array::from_fn(|index| index as u8)
    }

    #[test]
    fn public_keys_match_rfc7748() {
        assert_eq!(
            PairingKeyPair::from_secret(key32(RFC7748_ALICE_SECRET)).public,
            key32(RFC7748_ALICE_PUBLIC),
        );
        assert_eq!(
            PairingKeyPair::from_secret(key32(RFC7748_BOB_SECRET)).public,
            key32(RFC7748_BOB_PUBLIC),
        );
    }

    /// The box key is the X25519 (RFC 7748) shared secret followed by the code
    /// secret, fed to HKDF-SHA256 with the pairing info. The expected bytes come
    /// from two implementations outside this crate that agree: OpenSSL 4.0.3
    /// (`openssl kdf ... HKDF` over the RFC shared secret) and Python
    /// `cryptography` 51 (X25519 then HKDF).
    #[test]
    fn sealed_box_key_matches_an_independent_implementation() {
        let expected = "f2c66683a9811419d7ccc2195c878501ed44f9b8507b9d38c36573318c952bca";
        let code = pinned_code_secret();
        let alice_public = key32(RFC7748_ALICE_PUBLIC);
        let bob_public = key32(RFC7748_BOB_PUBLIC);
        // Both ends of the exchange derive the same key.
        let sender = sealed_box_key(
            &key32(RFC7748_ALICE_SECRET),
            &bob_public,
            &code,
            &alice_public,
            &bob_public,
        )
        .unwrap();
        let recipient = sealed_box_key(
            &key32(RFC7748_BOB_SECRET),
            &alice_public,
            &code,
            &alice_public,
            &bob_public,
        )
        .unwrap();
        assert_eq!(hex::encode(sender), expected);
        assert_eq!(hex::encode(recipient), expected);
    }

    /// A sealed box built outside this crate (Python `cryptography` 51) with
    /// Alice as the ephemeral sender, Bob as the recipient, and the pinned code
    /// secret.
    #[test]
    fn opens_a_pinned_sealed_box() {
        let sealed = hex::decode(concat!(
            "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a",
            "333333333333333333333333",
            "cfcd71d647b09ef851c8b78a98a46589a9ebfe1feac86e1b3cea71982711dbb6",
            "24bed491cde0e0f9ac0cdf2750cf62eb",
        ))
        .unwrap();
        assert_eq!(
            open_sealed_vault_key(&key32(RFC7748_BOB_SECRET), &pinned_code_secret(), &sealed)
                .unwrap(),
            [0x5Au8; KEY_BYTES],
        );
    }
}
