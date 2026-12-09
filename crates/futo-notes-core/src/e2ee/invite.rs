//! Agent-pairing invites: the one-time link that lets a new client (an agent
//! running the CLI) into a self-hosted vault without the password.
//!
//! A link is `{base_url}/pair/{token}#{secret}`. The token goes to the server,
//! which stores only its hash and redeems it once. The secret stays in the URL
//! fragment, which no HTTP client sends, so the server never sees it: it
//! derives the key that wraps the vault key the inviting device uploaded with
//! the invite. Holding the server's database is therefore not enough to open a
//! sealed key, and holding the link is the whole of the authority.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hkdf::Hkdf;
use sha2::Sha256;

use super::cipher::{
    aes_gcm_decrypt_with_aad, aes_gcm_encrypt_with_aad, os_random_bytes, IV_BYTES, KEY_BYTES,
    TAG_BYTES,
};
use super::E2eeError;

/// Characters in a token or a secret: 32 bytes, base64url with no padding.
pub const INVITE_PART_CHARS: usize = 43;

const INVITE_PART_BYTES: usize = 32;
/// Binds the wrap key to this use and this version.
const WRAP_INFO: &[u8] = b"futo-notes invite v1 wrap";
/// Prefix of the associated data; the token follows it, so a sealed key opens
/// only next to the invite it was made for.
const AAD_PREFIX: &[u8] = b"futo-notes invite v1|";
const PAIR_SEGMENT: &str = "/pair/";

/// A fresh token and secret for one invite.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteKeys {
    pub token: String,
    pub secret: String,
}

impl InviteKeys {
    pub fn generate() -> Self {
        Self {
            token: URL_SAFE_NO_PAD.encode(os_random_bytes::<INVITE_PART_BYTES>()),
            secret: URL_SAFE_NO_PAD.encode(os_random_bytes::<INVITE_PART_BYTES>()),
        }
    }
}

/// Redacted on purpose: either half lets someone into the vault.
impl std::fmt::Debug for InviteKeys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("InviteKeys(<redacted>)")
    }
}

/// The three parts of a parsed invite link.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteLink {
    /// The server, with no trailing slash.
    pub base_url: String,
    pub token: String,
    pub secret: String,
}

impl std::fmt::Debug for InviteLink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InviteLink")
            .field("base_url", &self.base_url)
            .field("token", &"<redacted>")
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// `{base_url}/pair/{token}#{secret}`, the base URL trimmed of a trailing slash.
pub fn invite_link(base_url: &str, token: &str, secret: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    format!("{base}{PAIR_SEGMENT}{token}#{secret}")
}

/// Reads a link a person or an agent pasted. Surrounding whitespace and one
/// layer of matching quotes are forgiven; anything else that is not exactly
/// the shape [`invite_link`] writes is [`E2eeError::InviteLinkInvalid`].
pub fn parse_invite_link(text: &str) -> Result<InviteLink, E2eeError> {
    let invalid = || E2eeError::InviteLinkInvalid;
    let text = strip_one_quote_layer(text.trim()).trim();
    let (before, secret) = text.split_once('#').ok_or_else(invalid)?;
    if before.len() < INVITE_PART_CHARS
        || !before.is_char_boundary(before.len() - INVITE_PART_CHARS)
    {
        return Err(invalid());
    }
    let (prefix, token) = before.split_at(before.len() - INVITE_PART_CHARS);
    let base_url = prefix.strip_suffix(PAIR_SEGMENT).ok_or_else(invalid)?;
    decode_part(token).ok_or_else(invalid)?;
    decode_part(secret).ok_or_else(invalid)?;
    if !is_http_base(base_url) {
        return Err(invalid());
    }
    Ok(InviteLink {
        base_url: base_url.trim_end_matches('/').to_owned(),
        token: token.to_owned(),
        secret: secret.to_owned(),
    })
}

/// Wraps the vault key for one invite: AES-256-GCM under a key derived from
/// the secret, with the token in the associated data. The result is
/// base64url (no padding) of `IV ‖ ciphertext ‖ tag`.
pub fn seal_invite_vault_key(
    secret: &str,
    token: &str,
    vault_key: &[u8; KEY_BYTES],
) -> Result<String, E2eeError> {
    let sealed = aes_gcm_encrypt_with_aad(&wrap_key(secret)?, vault_key, &aad(token))?;
    Ok(URL_SAFE_NO_PAD.encode(sealed))
}

/// Opens what [`seal_invite_vault_key`] made. A different secret, a different
/// token, or a tampered box fails to decrypt.
pub fn open_invite_vault_key(
    secret: &str,
    token: &str,
    sealed: &str,
) -> Result<[u8; KEY_BYTES], E2eeError> {
    let raw = URL_SAFE_NO_PAD
        .decode(sealed.trim())
        .map_err(|_| E2eeError::InviteSealedKeyFormat)?;
    if raw.len() != IV_BYTES + KEY_BYTES + TAG_BYTES {
        return Err(E2eeError::InviteSealedKeyFormat);
    }
    let opened = aes_gcm_decrypt_with_aad(&wrap_key(secret)?, &raw, &aad(token))?;
    opened.try_into().map_err(|_| E2eeError::Decrypt)
}

fn wrap_key(secret: &str) -> Result<[u8; KEY_BYTES], E2eeError> {
    let secret = decode_part(secret).ok_or(E2eeError::InviteLinkInvalid)?;
    let mut out = [0u8; KEY_BYTES];
    Hkdf::<Sha256>::new(None, &secret)
        .expand(WRAP_INFO, &mut out)
        .expect("HKDF-SHA256 never errors for a 32-byte output");
    Ok(out)
}

fn aad(token: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_PREFIX.len() + token.len());
    aad.extend_from_slice(AAD_PREFIX);
    aad.extend_from_slice(token.as_bytes());
    aad
}

/// 43 base64url characters that decode to exactly 32 bytes (the decoder also
/// refuses a non-canonical last character).
fn decode_part(part: &str) -> Option<[u8; INVITE_PART_BYTES]> {
    if part.len() != INVITE_PART_CHARS {
        return None;
    }
    URL_SAFE_NO_PAD.decode(part).ok()?.try_into().ok()
}

fn strip_one_quote_layer(text: &str) -> &str {
    for quote in ['\'', '"'] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    text
}

fn is_http_base(base: &str) -> bool {
    let lower = base.to_ascii_lowercase();
    let host = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    match host {
        Some(rest) => {
            !rest.is_empty()
                && !rest.starts_with('/')
                && !base
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || c == '#')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::e2ee::cipher::aes_gcm_encrypt_with_iv_and_aad;

    fn counting(start: u8) -> [u8; 32] {
        std::array::from_fn(|index| start + index as u8)
    }

    const TOKEN: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    const SECRET: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";
    const SERVER: &str = "https://notes.example.net";

    /// Known answer from an independent implementation (Node.js `crypto`:
    /// `hkdfSync('sha256', secret, '', info, 32)` and `aes-256-gcm` with
    /// `setAAD`), not from this crate. Every client that pairs, on every
    /// platform, must produce and accept exactly these bytes.
    #[test]
    fn sealing_matches_an_independent_implementation() {
        assert_eq!(URL_SAFE_NO_PAD.encode(counting(0)), TOKEN);
        assert_eq!(URL_SAFE_NO_PAD.encode(counting(0x20)), SECRET);
        assert_eq!(
            hex::encode(wrap_key(SECRET).unwrap()),
            "083cf35f1192d01c94402be60385ae3c162bf830da86003a2b2c0d1de1472267"
        );
        let iv: [u8; IV_BYTES] = std::array::from_fn(|index| 0xa0 + index as u8);
        let vault_key = counting(0x40);
        let sealed = aes_gcm_encrypt_with_iv_and_aad(
            &wrap_key(SECRET).unwrap(),
            &iv,
            &vault_key,
            &aad(TOKEN),
        )
        .unwrap();
        let expected =
            "oKGio6Slpqeoqaqr1mkb9zBc9XU82AEviG8Qwk2Q1XYvRXKLJcNw3-GeygVuj2zdBJo7BjY2T0u0T-G6";
        assert_eq!(URL_SAFE_NO_PAD.encode(&sealed), expected);
        assert_eq!(
            open_invite_vault_key(SECRET, TOKEN, expected).unwrap(),
            vault_key
        );
    }

    #[test]
    fn generated_parts_are_43_base64url_characters_and_distinct() {
        let keys = InviteKeys::generate();
        assert_eq!(keys.token.len(), INVITE_PART_CHARS);
        assert_eq!(keys.secret.len(), INVITE_PART_CHARS);
        assert!(decode_part(&keys.token).is_some());
        assert!(decode_part(&keys.secret).is_some());
        assert_ne!(keys.token, keys.secret);
        assert_ne!(InviteKeys::generate(), keys);
        assert!(!format!("{keys:?}").contains(&keys.secret));
    }

    #[test]
    fn seal_open_round_trip_with_fresh_iv() {
        let keys = InviteKeys::generate();
        let vault_key = counting(9);
        let first = seal_invite_vault_key(&keys.secret, &keys.token, &vault_key).unwrap();
        let second = seal_invite_vault_key(&keys.secret, &keys.token, &vault_key).unwrap();
        assert_ne!(first, second, "every seal draws a new IV");
        assert_eq!(first.len(), 80);
        for sealed in [first, second] {
            assert_eq!(
                open_invite_vault_key(&keys.secret, &keys.token, &sealed).unwrap(),
                vault_key
            );
        }
    }

    #[test]
    fn a_sealed_key_opens_only_with_its_own_secret_and_token() {
        let keys = InviteKeys::generate();
        let other = InviteKeys::generate();
        let sealed = seal_invite_vault_key(&keys.secret, &keys.token, &counting(1)).unwrap();
        assert!(matches!(
            open_invite_vault_key(&other.secret, &keys.token, &sealed),
            Err(E2eeError::Decrypt)
        ));
        assert!(matches!(
            open_invite_vault_key(&keys.secret, &other.token, &sealed),
            Err(E2eeError::Decrypt)
        ));
        let mut tampered = URL_SAFE_NO_PAD.decode(&sealed).unwrap();
        tampered[IV_BYTES] ^= 1;
        assert!(matches!(
            open_invite_vault_key(&keys.secret, &keys.token, &URL_SAFE_NO_PAD.encode(tampered)),
            Err(E2eeError::Decrypt)
        ));
    }

    #[test]
    fn a_malformed_sealed_key_is_a_format_error() {
        for sealed in [
            "",
            "not base64!",
            "AAAA",
            &URL_SAFE_NO_PAD.encode([0u8; 61]),
        ] {
            assert!(
                matches!(
                    open_invite_vault_key(SECRET, TOKEN, sealed),
                    Err(E2eeError::InviteSealedKeyFormat)
                ),
                "{sealed:?}"
            );
        }
    }

    #[test]
    fn a_built_link_parses_back() {
        let link = invite_link("https://notes.example.net/", TOKEN, SECRET);
        assert_eq!(link, format!("{SERVER}/pair/{TOKEN}#{SECRET}"));
        assert_eq!(
            parse_invite_link(&link).unwrap(),
            InviteLink {
                base_url: SERVER.into(),
                token: TOKEN.into(),
                secret: SECRET.into(),
            }
        );
    }

    #[test]
    fn parsing_forgives_whitespace_and_one_layer_of_quotes() {
        let link = format!("{SERVER}/pair/{TOKEN}#{SECRET}");
        for pasted in [
            format!("  {link}\n"),
            format!("'{link}'"),
            format!("\"{link}\""),
            format!(" ' {link} ' "),
        ] {
            assert_eq!(
                parse_invite_link(&pasted).unwrap().token,
                TOKEN,
                "{pasted:?}"
            );
        }
    }

    #[test]
    fn a_base_url_may_carry_a_port_and_a_path() {
        for base in [
            "http://127.0.0.1:3131",
            "https://example.net/notes",
            "https://example.net/pair/notes",
            "HTTPS://Example.net",
        ] {
            let parsed = parse_invite_link(&format!("{base}/pair/{TOKEN}#{SECRET}")).unwrap();
            assert_eq!(parsed.base_url, base);
        }
    }

    #[test]
    fn everything_else_is_link_invalid() {
        let short = &TOKEN[..42];
        let non_canonical = format!("{}9", &SECRET[..42]); // trailing bits set
        let cases = [
            String::new(),
            "   ".into(),
            format!("{SERVER}/pair/{TOKEN}"),
            format!("{SERVER}/pair/{TOKEN}#"),
            format!("{SERVER}/pair/{short}#{SECRET}"),
            format!("{SERVER}/pair/{TOKEN}x#{SECRET}"),
            format!("{SERVER}/pair/{TOKEN}#{SECRET}x"),
            format!("{SERVER}/pair/{TOKEN}#{}", &SECRET[..42]),
            format!("{SERVER}/pair/{TOKEN}#{non_canonical}"),
            format!("{SERVER}/pair/{}+#{SECRET}", &TOKEN[..42]),
            format!("{SERVER}/pairs/{TOKEN}#{SECRET}"),
            format!("{SERVER}/{TOKEN}#{SECRET}"),
            format!("ftp://example.net/pair/{TOKEN}#{SECRET}"),
            format!("example.net/pair/{TOKEN}#{SECRET}"),
            format!("https:///pair/{TOKEN}#{SECRET}"),
            format!("https:///x/pair/{TOKEN}#{SECRET}"),
            format!("/pair/{TOKEN}#{SECRET}"),
            format!("https://exa mple.net/pair/{TOKEN}#{SECRET}"),
            format!("'{SERVER}/pair/{TOKEN}#{SECRET}\""),
            format!("''{SERVER}/pair/{TOKEN}#{SECRET}''"),
            format!("{SERVER}/pair/{TOKEN}#{SECRET}#{SECRET}"),
            format!("{SERVER}/pair/{TOKEN}?x=1#{SECRET}"),
            format!("{SERVER}/pair/{TOKEN}é#{SECRET}"),
            format!("{SERVER}/pair/é{}#{SECRET}", &TOKEN[1..]),
        ];
        for case in cases {
            assert!(
                matches!(parse_invite_link(&case), Err(E2eeError::InviteLinkInvalid)),
                "{case:?} parsed"
            );
        }
    }

    #[test]
    fn the_debug_form_never_shows_the_secret() {
        let parsed = parse_invite_link(&format!("{SERVER}/pair/{TOKEN}#{SECRET}")).unwrap();
        let shown = format!("{parsed:?}");
        assert!(!shown.contains(SECRET) && !shown.contains(TOKEN), "{shown}");
    }
}
