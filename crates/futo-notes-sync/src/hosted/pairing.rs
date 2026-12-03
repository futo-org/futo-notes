//! QR pairing: the new device shows a code, the unlocked device seals the
//! vault key to it, and the relay carries the ciphertext between them.
//!
//! The new device is already signed in but holds no vault key. It mints a
//! one-time X25519 keypair, opens a pairing on the server's account-scoped
//! relay, and shows the pairing id, the public half, and its own name and
//! platform as a QR code. The already-unlocked device scans that code, shows
//! one confirmation naming the new device, seals the vault key to the public
//! key, and posts it. The new device has been polling since it drew the code,
//! so it collects the ciphertext, opens it, and keeps the key (ADR 0003,
//! decision 5; server ADR 0008 is the wire contract).
//!
//! Two properties are structural rather than remembered:
//!
//! * **The private half never leaves this device.** It lives in
//!   [`PendingPairing`], which is private to this module, is never returned,
//!   and dies with the process. Nothing hands it to a shell, and
//!   [`futo_notes_core::e2ee::PairingKeyPair`] redacts it from `Debug`.
//! * **Nothing is posted without the confirm step.** Parsing a scanned code
//!   ([`HostedSetup::complete_pairing`]) touches no network and no crypto; it
//!   answers with a [`PairingRequest`], and [`HostedSetup::confirm_pairing`]
//!   is the only thing that takes one. A `PairingRequest` cannot be built any
//!   other way, so a wrong scan cannot send a vault key.

use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use base64::Engine;
use futo_notes_core::e2ee::{
    generate_pairing_code_secret, open_sealed_vault_key, seal_vault_key, PairingKeyPair,
    PAIRING_CODE_SECRET_BYTES, PAIRING_KEY_BYTES,
};
use serde::{Deserialize, Serialize};

use super::poll::PollSchedule;
use super::{HostedError, HostedSetup, WaitRequest, Waited};

/// The relay's own window, from creation (server ADR 0008). Used only when a
/// server answers with an `expires_at` this client cannot read; the server's
/// value is what a pairing actually lives by.
const PAIRING_WINDOW: Duration = Duration::from_secs(300);

/// How close to the deadline a `404` still counts as expiry.
///
/// The relay enforces expiry when it reads the row, and this device's copy of
/// the deadline came off the same timestamp — but two clocks and a round trip
/// mean the two moments are never exactly the same one. Without this, whether
/// a person is told "that code expired, show a new one" or "that code is no
/// longer valid" would come down to a few milliseconds.
const EXPIRY_GRACE: Duration = Duration::from_secs(5);

/// The relay stores each string at up to 1024 characters and answers `400`
/// over that. A device name from an operating system is never this long, so
/// the bound is a guard rather than a rule anyone meets.
const MAX_FIELD_BYTES: usize = 1024;

/// The QR payload's format tag and version. A scanner points at whatever is
/// in front of it, so a code that is not this is refused rather than
/// half-parsed. Version 2 added the code secret; a build that speaks only 1
/// refuses a version-2 code instead of sealing the key without it.
const PAYLOAD_VERSION: u8 = 2;

/// What the new device shows, and how long it has to be scanned.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode {
    /// The string to render as a QR code. A scanner hands exactly this back
    /// to [`HostedSetup::complete_pairing`] on the other device.
    pub payload: String,
    /// RFC 3339, five minutes from creation, straight from the relay. The
    /// clock is not restarted by the key being posted.
    pub expires_at: String,
}

/// Redacted on purpose: the payload carries the code secret.
impl std::fmt::Debug for PairingCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairingCode")
            .field("payload", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// A scanned pairing code, parsed and nothing more.
///
/// Only [`HostedSetup::complete_pairing`] builds one and only
/// [`HostedSetup::confirm_pairing`] takes one, which is what makes the confirm
/// sheet a real gate instead of a convention: there is no way to reach the
/// relay with a scanned string that has not been through it.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingRequest {
    id: String,
    public_key: [u8; PAIRING_KEY_BYTES],
    code_secret: [u8; PAIRING_CODE_SECRET_BYTES],
    device_name: String,
    platform: String,
}

/// Redacted on purpose: the code secret must never reach a log.
impl std::fmt::Debug for PairingRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairingRequest")
            .field("id", &self.id)
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .field("code_secret", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl PairingRequest {
    /// What the new device calls itself — the name the confirmation sheet
    /// shows. Self-reported by that device and rendered verbatim.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// `ios`, `android`, or `desktop`, as the new device reported itself.
    pub fn platform(&self) -> &str {
        &self.platform
    }
}

/// How waiting for the other device ended. Only these two: an expired code and
/// a pairing the relay will not serve are [`HostedError`]s instead, because
/// each is something for a person to do about, and neither of these is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingOutcome {
    /// The key arrived, opened, and is kept. This device is unlocked.
    Paired,
    /// The app stopped waiting — the pairing screen was left. The code is
    /// still live until it expires; showing it again means a new code.
    Cancelled,
}

/// The one-time keypair, the code secret, and the pairing they belong to, held
/// only in memory for the few minutes between drawing the code and collecting
/// the key.
///
/// No `Debug`: the secret half is in here.
pub(super) struct PendingPairing {
    id: String,
    keys: PairingKeyPair,
    code_secret: [u8; PAIRING_CODE_SECRET_BYTES],
    /// When the relay stops serving this pairing, measured on this device's
    /// own clock so a `404` after it can be reported as expiry rather than as
    /// a pairing somebody else spent.
    deadline: Instant,
}

/// The QR payload on the wire. Named and versioned so a QR code that is not a
/// FUTO Notes pairing code is refused outright.
#[derive(Serialize, Deserialize)]
struct Payload {
    futo_notes_pairing: u8,
    id: String,
    /// The one-time X25519 public key, 32 bytes as unpadded base64url.
    public_key: String,
    /// 32 random bytes as unpadded base64url, in the code and nowhere else:
    /// the relay is never given it.
    code_secret: String,
    device_name: String,
    platform: String,
}

/// What this build calls itself on the other device's confirmation sheet.
/// Derived here so three shells cannot each pick their own word for it.
fn device_platform() -> &'static str {
    if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_os = "android") {
        "android"
    } else {
        "desktop"
    }
}

impl HostedSetup {
    /// Opens a pairing and returns the code for this device to show.
    ///
    /// Called on the **new** device, which is signed in and has no vault key.
    /// It mints a one-time keypair and a code secret, publishes the public half
    /// to the relay with `device_name` and this build's platform, and keeps the
    /// private half and the code secret here. The code secret goes into the QR
    /// code only. Follow it with [`HostedSetup::await_pairing`].
    ///
    /// Calling it again abandons the previous pairing — which is what a person
    /// pressing "show a new code" means. The abandoned one ages out on the
    /// relay's own five-minute clock.
    pub async fn begin_pairing(&self, device_name: &str) -> Result<PairingCode, HostedError> {
        let http = self.authorized().await?;
        let keys = PairingKeyPair::generate();
        let code_secret = generate_pairing_code_secret();
        let public_key = BASE64URL.encode(keys.public);
        let device_name = bounded(device_name);
        let created = http
            .create_pairing(&public_key, device_name, device_platform())
            .await?;

        // The same four values the relay was given, which is what makes the
        // code self-contained: the server stores them and never serves them
        // back, so the QR payload is the only place the scanning device can
        // read the public key and the name from. Plus the code secret, which
        // the relay never sees.
        let payload = Payload {
            futo_notes_pairing: PAYLOAD_VERSION,
            id: created.id.clone(),
            public_key,
            code_secret: BASE64URL.encode(code_secret),
            device_name: device_name.to_owned(),
            platform: device_platform().to_owned(),
        };
        let payload = serde_json::to_string(&payload)
            .map_err(|error| HostedError::Server(format!("building the pairing code: {error}")))?;

        *self.pairing.lock().expect("pending pairing lock") = Some(PendingPairing {
            id: created.id,
            keys,
            code_secret,
            deadline: Instant::now() + remaining(&created.expires_at),
        });
        Ok(PairingCode {
            payload,
            expires_at: created.expires_at,
        })
    }

    /// Reads a scanned pairing code, on the **unlocked** device.
    ///
    /// This is the whole of what a scan does: it parses, and it answers with
    /// the name to put on the confirmation sheet. Nothing is sent, nothing is
    /// read from the secret store, and no vault key is touched — so a scan of
    /// the wrong QR code costs a message and nothing else. The key goes out
    /// only from [`HostedSetup::confirm_pairing`].
    pub fn complete_pairing(&self, scanned: &str) -> Result<PairingRequest, HostedError> {
        let payload: Payload =
            serde_json::from_str(scanned.trim()).map_err(|_| HostedError::PairingCodeInvalid)?;
        if payload.futo_notes_pairing != PAYLOAD_VERSION {
            return Err(HostedError::PairingCodeInvalid);
        }
        let public_key: [u8; PAIRING_KEY_BYTES] = BASE64URL
            .decode(&payload.public_key)
            .map_err(|_| HostedError::PairingCodeInvalid)?
            .try_into()
            .map_err(|_| HostedError::PairingCodeInvalid)?;
        let code_secret: [u8; PAIRING_CODE_SECRET_BYTES] = BASE64URL
            .decode(&payload.code_secret)
            .map_err(|_| HostedError::PairingCodeInvalid)?
            .try_into()
            .map_err(|_| HostedError::PairingCodeInvalid)?;
        if payload.id.is_empty()
            || payload.device_name.is_empty()
            || payload.platform.is_empty()
            || payload.id.len() > MAX_FIELD_BYTES
            || payload.device_name.len() > MAX_FIELD_BYTES
            || payload.platform.len() > MAX_FIELD_BYTES
        {
            return Err(HostedError::PairingCodeInvalid);
        }
        Ok(PairingRequest {
            id: payload.id,
            public_key,
            code_secret,
            device_name: payload.device_name,
            platform: payload.platform,
        })
    }

    /// The confirm step: seals this device's vault key to the scanned public
    /// key and code secret and posts it to the relay. This is the only thing that sends a
    /// vault key anywhere, and the only way to reach it is with a
    /// [`PairingRequest`] that [`HostedSetup::complete_pairing`] produced.
    ///
    /// The server relays ciphertext it cannot open and deletes it the moment
    /// the new device collects it.
    pub async fn confirm_pairing(&self, request: &PairingRequest) -> Result<(), HostedError> {
        let vault_key = self
            .stored_vault_key()
            .await?
            .ok_or(HostedError::VaultLocked)?;
        let sealed = seal_vault_key(&request.public_key, &request.code_secret, &vault_key)
            .map_err(|error| HostedError::Crypto(error.to_string()))?;
        self.authorized()
            .await?
            .deliver_pairing_key(&request.id, &BASE64URL.encode(sealed))
            .await
    }

    /// Waits on the **new** device for the other one to answer, then opens the
    /// sealed key and keeps it. When this returns [`PairingOutcome::Paired`]
    /// the vault is unlocked: the key and the session token are in this
    /// device's secret store, and [`HostedSetup::current_step`] answers
    /// `Ready`.
    ///
    /// A person who declines on the other device sends nothing, so declining
    /// and walking away are the same thing seen from here: the wait ends at
    /// the code's expiry with [`HostedError::PairingExpired`].
    pub async fn await_pairing(&self, request: WaitRequest) -> Result<PairingOutcome, HostedError> {
        let (id, secret, code_secret, deadline) = {
            let pending = self.pairing.lock().expect("pending pairing lock");
            let pending = pending.as_ref().ok_or(HostedError::PairingNotStarted)?;
            (
                pending.id.clone(),
                pending.keys.secret,
                pending.code_secret,
                pending.deadline,
            )
        };
        // The wait never outlives what it is waiting on: the relay stops
        // serving this pairing at its own five-minute mark.
        let schedule = PollSchedule {
            give_up_after: deadline.saturating_duration_since(Instant::now()),
            ..PollSchedule::PAIRING
        };

        let waited = self
            .wait(request, schedule, || async {
                // Per poll, not per wait: `authorized` is where the TLS trust
                // is re-checked, so a root removed while the code is on screen
                // ends the wait instead of vouching for the rest of it.
                match self.authorized().await?.collect_pairing(&id).await? {
                    crate::server::PairingPoll::Pending => Ok(None),
                    crate::server::PairingPoll::Delivered(ciphertext) => Ok(Some(ciphertext)),
                    // Unknown, expired, already collected, or another
                    // account's — the relay answers all four alike, and this
                    // client does not pretend to tell them apart. Past our own
                    // copy of the deadline it can only be expiry.
                    crate::server::PairingPoll::Gone => {
                        Err(if Instant::now() + EXPIRY_GRACE >= deadline {
                            HostedError::PairingExpired
                        } else {
                            HostedError::PairingRefused
                        })
                    }
                }
            })
            .await?;

        let ciphertext = match waited {
            Waited::Got(ciphertext) => ciphertext,
            Waited::Cancelled => return Ok(PairingOutcome::Cancelled),
            Waited::GaveUp => return Err(HostedError::PairingExpired),
        };

        let sealed = BASE64URL.decode(&ciphertext).map_err(|error| {
            HostedError::Crypto(format!("the sealed vault key is not base64url: {error}"))
        })?;
        let vault_key = open_sealed_vault_key(&secret, &code_secret, &sealed)
            .map_err(|error| HostedError::Crypto(error.to_string()))?;
        self.keep(vault_key).await?;
        // Spent: the relay deleted it when it served the key, and the secrets
        // have no second use.
        *self.pairing.lock().expect("pending pairing lock") = None;
        Ok(PairingOutcome::Paired)
    }
}

/// How long this pairing has left, from the relay's own `expires_at`. A
/// timestamp this client cannot read falls back to the window the contract
/// states, so an unreadable answer is a bounded wait rather than an endless
/// one; an expiry already in the past is no wait at all.
fn remaining(expires_at: &str) -> Duration {
    let Ok(expiry) =
        time::OffsetDateTime::parse(expires_at, &time::format_description::well_known::Rfc3339)
    else {
        return PAIRING_WINDOW;
    };
    let nanos =
        expiry.unix_timestamp_nanos() - time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    if nanos <= 0 {
        return Duration::ZERO;
    }
    // Capped at the contract's own window either way: a timestamp far enough
    // out to overflow the arithmetic, or simply further out than a pairing may
    // live, must not turn into a wait that never ends.
    u64::try_from(nanos)
        .map(Duration::from_nanos)
        .unwrap_or(PAIRING_WINDOW)
        .min(PAIRING_WINDOW)
}

/// Trims a string to what the relay will store, on a character boundary.
fn bounded(value: &str) -> &str {
    if value.len() <= MAX_FIELD_BYTES {
        return value;
    }
    let mut end = MAX_FIELD_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

#[cfg(test)]
mod tests;
