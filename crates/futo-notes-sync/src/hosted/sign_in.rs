//! Signing in with FUTO: OIDC through the hosted API, with PKCE, returning to
//! the app on a redirect.
//!
//! [`HostedSetup::begin_sign_in`] mints a PKCE verifier and a `state`, keeps
//! both in this device's secret store, and answers with the URL a shell opens
//! in the system browser or the platform's auth sheet. The person signs in;
//! the API redirects the browser to the app's redirect URI with a one-time
//! `code` and the same `state`. The shell hands that whole URL to
//! [`HostedSetup::complete_sign_in`], which checks it against what was kept,
//! swaps the code and the verifier for the session at
//! `POST /api/auth/oidc/token`, and keeps the session token and the storage
//! refresh token (`docs/openapi-hosted.yaml` `startSignIn`, `redeemAppCode`).
//!
//! **The sign-in in progress survives the process.** On a phone the app is
//! often killed while the browser is in front; the redirect then starts a new
//! process, which finds the verifier and `state` where the old one left them.
//!
//! Three rules a shell cannot get wrong, because they live here:
//!
//! - A redirect is completed only if it goes to the redirect URI this device
//!   asked for **and** carries this device's `state`. Anything else is
//!   [`HostedError::SignInMismatch`] and leaves the sign-in in progress alone,
//!   so a stray or forged redirect can neither complete nor cancel it.
//! - A sign-in is spent once the server has answered for it: a refusal on the
//!   redirect, a code the API turned down, or a session. Only an answer that
//!   never arrived leaves it in place, so the same redirect can be retried.
//! - The verifier never leaves Rust, and nothing here logs it or the code.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use super::vault::blocking_secrets;
use super::{HostedError, HostedSession, HostedSetup};

/// The custom scheme release builds sign in through (server launch plan A5).
pub const RELEASE_REDIRECT_SCHEME: &str = "tech.futo.notes";
/// The custom scheme dev builds sign in through, so a dev and a release app
/// installed side by side never claim each other's redirects.
pub const DEV_REDIRECT_SCHEME: &str = "tech.futo.notes.dev";

/// The path every app redirect uses. One path for all three shells, so the
/// iOS callback scheme, the Android intent filter and the desktop listener
/// are all checking for the same URL.
const REDIRECT_PATH: &str = "/sign-in";

/// The longest `device_name` the API accepts, in characters, once trimmed.
const MAX_DEVICE_NAME_CHARS: usize = 100;

/// How long a sign-in in progress is worth keeping. The API's own login
/// state lives ten minutes; past this, the browser can no longer finish it.
const PENDING_SIGN_IN_LIFETIME_SECS: i64 = 15 * 60;

/// The redirect URI a mobile app signs in with: `tech.futo.notes:/sign-in`,
/// or the `.dev` scheme for a dev build. Desktop listens on loopback instead
/// and passes its own `http://127.0.0.1:<port>/sign-in`.
pub fn app_redirect_uri(dev_build: bool) -> String {
    let scheme = if dev_build {
        DEV_REDIRECT_SCHEME
    } else {
        RELEASE_REDIRECT_SCHEME
    };
    format!("{scheme}:{REDIRECT_PATH}")
}

/// The redirect URI desktop signs in with: a loopback listener on `port`,
/// on the same path as the app schemes (RFC 8252 section 7.3).
pub fn loopback_redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{REDIRECT_PATH}")
}

/// The sign-in this device is waiting on, as kept in its secret store.
///
/// No `Debug`: the verifier is in here.
#[derive(Serialize, Deserialize)]
struct PendingSignIn {
    /// The API the code will come from. A code is only ever swapped where its
    /// sign-in began, so a process pointed at another server cannot hand this
    /// verifier to it.
    server_url: String,
    redirect_uri: String,
    state: String,
    verifier: String,
    /// Unix seconds.
    created_at: i64,
}

fn now_secs() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

impl HostedSetup {
    /// Starts a sign-in and answers with the URL to open in a browser.
    ///
    /// `redirect_uri` is where the API sends the browser back: the app's
    /// custom scheme ([`app_redirect_uri`]) on a phone, a loopback address on
    /// desktop. `reauthenticate` makes the identity provider ask for
    /// credentials even when it remembers the person, which is what deleting
    /// the account needs ([`HostedError::ReauthenticationRequired`]).
    ///
    /// The verifier and `state` are in the secret store before the URL is
    /// returned, so a process that dies while the browser is open can still
    /// complete the sign-in. Calling this again replaces them: the person
    /// pressed the button again, and the earlier browser tab's redirect is no
    /// longer the one this device is waiting for.
    pub async fn begin_sign_in(
        &self,
        redirect_uri: &str,
        reauthenticate: bool,
    ) -> Result<String, HostedError> {
        let redirect = allowed_redirect(redirect_uri)?;
        let pending = PendingSignIn {
            server_url: self.server_url().to_owned(),
            redirect_uri: redirect.to_string(),
            state: random_token(),
            verifier: random_token(),
            created_at: now_secs(),
        };
        let mut url = Url::parse(&format!("{}/api/auth/oidc/start", self.server_url()))
            .map_err(|error| HostedError::Network(format!("invalid server URL: {error}")))?;
        url.query_pairs_mut()
            .append_pair("redirect_uri", &pending.redirect_uri)
            .append_pair("code_challenge", &challenge(&pending.verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &pending.state);
        if reauthenticate {
            url.query_pairs_mut().append_pair("reauthenticate", "true");
        }

        let kept = serde_json::to_string(&pending)
            .map_err(|error| HostedError::SecretStore(error.to_string()))?;
        let secrets = self.secrets()?;
        blocking_secrets(secrets, move |store| {
            let _writes = crate::hosted::secrets::secret_writes();
            store.set_pending_sign_in(&kept)
        })
        .await?;
        Ok(url.into())
    }

    /// Finishes the sign-in the browser just came back from, and keeps the
    /// session. `callback_url` is the whole redirect the shell received;
    /// `device_name` is what the devices list will call this session.
    ///
    /// After it returns, call [`HostedSetup::connect_sync`] again if sync was
    /// running: a new session replaces the one this device held, and the
    /// session it replaces is signed out.
    pub async fn complete_sign_in(
        &self,
        callback_url: &str,
        device_name: &str,
    ) -> Result<HostedSession, HostedError> {
        let secrets = self.secrets()?;
        let pending = blocking_secrets(secrets, |store| store.pending_sign_in())
            .await?
            .and_then(|kept| serde_json::from_str::<PendingSignIn>(&kept).ok())
            .ok_or(HostedError::SignInMismatch)?;
        let callback = Url::parse(callback_url.trim()).map_err(|_| HostedError::SignInMismatch)?;
        if !same_endpoint(&callback, &pending.redirect_uri)
            || pending.server_url != self.server_url()
        {
            return Err(HostedError::SignInMismatch);
        }
        let query = |name: &str| {
            callback
                .query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        let returned_state = query("state").unwrap_or_default();
        if !constant_time_eq(returned_state.as_bytes(), pending.state.as_bytes()) {
            return Err(HostedError::SignInMismatch);
        }

        // From here the redirect is this device's own, so whatever it says
        // ends this sign-in — except an answer from the API that never came.
        let state = pending.state.clone();
        if now_secs() - pending.created_at > PENDING_SIGN_IN_LIFETIME_SECS {
            self.forget_pending_sign_in(&state).await;
            return Err(HostedError::SignInExpired);
        }
        if let Some(error) = query("error") {
            self.forget_pending_sign_in(&state).await;
            return Err(match error.as_str() {
                "reauthentication_required" => HostedError::ReauthenticationRequired,
                "signup_not_allowed" => HostedError::SignUpNotAllowed,
                _ => HostedError::SignInRefused {
                    error: oauth_error_code(&error),
                },
            });
        }
        let Some(code) = query("code").filter(|code| !code.is_empty()) else {
            self.forget_pending_sign_in(&state).await;
            return Err(HostedError::SignInRefused {
                error: "invalid_request".into(),
            });
        };

        let signed_in = match self
            .http()?
            .redeem_sign_in_code(
                &code,
                &pending.verifier,
                device_name_for_server(device_name),
            )
            .await
        {
            Ok(signed_in) => signed_in,
            // Nothing reached the server, or it failed before deciding: the
            // code may still be good, so the same redirect can be retried.
            Err(error @ (HostedError::Network(_) | HostedError::Server(_))) => return Err(error),
            Err(error) => {
                self.forget_pending_sign_in(&state).await;
                return Err(error);
            }
        };
        let kept = self
            .keep_session(
                signed_in.token,
                signed_in.storage_refresh_token,
                signed_in.user,
            )
            .await;
        // The code is spent whether or not the session could be kept.
        self.forget_pending_sign_in(&state).await;
        kept
    }

    /// Where the sign-in in progress asked the browser to come back, if one is
    /// still worth waiting for: begun against this server, and young enough
    /// for the browser to finish it. A desktop that restarts while the browser
    /// is open listens there again, because the redirect it is waiting for
    /// carries that address and nothing else.
    pub async fn pending_sign_in_redirect(&self) -> Result<Option<String>, HostedError> {
        let secrets = self.secrets()?;
        let pending = blocking_secrets(secrets, |store| store.pending_sign_in())
            .await?
            .and_then(|kept| serde_json::from_str::<PendingSignIn>(&kept).ok());
        Ok(pending
            .filter(|pending| pending.server_url == self.server_url())
            .filter(|pending| now_secs() - pending.created_at <= PENDING_SIGN_IN_LIFETIME_SECS)
            .map(|pending| pending.redirect_uri))
    }

    /// Forgets the sign-in in progress: the person closed the browser, or
    /// left the screen that was waiting for it. A redirect that arrives
    /// afterwards is [`HostedError::SignInMismatch`].
    pub async fn cancel_sign_in(&self) -> Result<(), HostedError> {
        let secrets = self.secrets()?;
        blocking_secrets(secrets, |store| {
            let _writes = crate::hosted::secrets::secret_writes();
            store.delete_pending_sign_in()
        })
        .await
    }

    /// Forgets the sign-in this call was finishing — and only that one: a
    /// newer sign-in begun meanwhile (the person pressed the button again)
    /// keeps its own. Best-effort, because every caller is already reporting
    /// something more useful than a secret store that would not delete.
    async fn forget_pending_sign_in(&self, state: &str) {
        let Ok(secrets) = self.secrets() else {
            return;
        };
        let state = state.to_owned();
        let _ = blocking_secrets(secrets, move |store| {
            let _writes = crate::hosted::secrets::secret_writes();
            let current = store
                .pending_sign_in()?
                .and_then(|kept| serde_json::from_str::<PendingSignIn>(&kept).ok());
            match current {
                Some(current) if current.state != state => Ok(()),
                _ => store.delete_pending_sign_in(),
            }
        })
        .await;
    }
}

/// The redirect's `error`, as a code a shell can branch on: an OAuth error
/// code is lowercase letters and underscores; anything else is `other`
/// rather than free text carried to the screen.
fn oauth_error_code(error: &str) -> String {
    if !error.is_empty()
        && error.len() <= 64
        && error
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
    {
        error.to_owned()
    } else {
        "other".to_owned()
    }
}

/// A redirect URI the API will accept, checked here so a mis-wired shell
/// fails before a browser opens rather than on the API's error page: one of
/// the two app schemes, or loopback `http` on an IP literal with a port
/// (RFC 8252 section 7.3), with no fragment and no user info.
fn allowed_redirect(redirect_uri: &str) -> Result<Url, HostedError> {
    let refused = || {
        HostedError::Server(format!(
            "{redirect_uri} is not a redirect address this app can sign in with"
        ))
    };
    let url = Url::parse(redirect_uri).map_err(|_| refused())?;
    if url.fragment().is_some() || !url.username().is_empty() || url.password().is_some() {
        return Err(refused());
    }
    let loopback_host = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    let loopback = url.scheme() == "http" && url.port().is_some() && loopback_host;
    let app = matches!(url.scheme(), RELEASE_REDIRECT_SCHEME | DEV_REDIRECT_SCHEME);
    if loopback || app {
        Ok(url)
    } else {
        Err(refused())
    }
}

/// Whether a redirect went to the address this sign-in asked for: the same
/// scheme, host, port and path. The query is the redirect's own.
fn same_endpoint(callback: &Url, redirect_uri: &str) -> bool {
    let Ok(expected) = Url::parse(redirect_uri) else {
        return false;
    };
    callback.scheme() == expected.scheme()
        && callback.host_str() == expected.host_str()
        && callback.port_or_known_default() == expected.port_or_known_default()
        && callback.path() == expected.path()
}

/// 32 random bytes as unpadded base64url: 43 characters, which is a valid
/// PKCE verifier (RFC 7636 section 4.1) and an unguessable `state`.
fn random_token() -> String {
    BASE64URL.encode(futo_notes_core::e2ee::generate_vault_key())
}

/// The S256 challenge for a verifier (RFC 7636 section 4.2).
fn challenge(verifier: &str) -> String {
    BASE64URL.encode(Sha256::digest(verifier.as_bytes()))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |differs, (a, b)| differs | (a ^ b))
            == 0
}

/// The name the API will take: trimmed, at most 100 characters, or none at
/// all (the devices list then shows the User-Agent). Cut rather than refused,
/// because a long name is no reason to fail a sign-in.
fn device_name_for_server(device_name: &str) -> Option<&str> {
    let trimmed = device_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let end = trimmed
        .char_indices()
        .nth(MAX_DEVICE_NAME_CHARS)
        .map_or(trimmed.len(), |(at, _)| at);
    Some(trimmed[..end].trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7636 appendix B.
    #[test]
    fn the_challenge_is_the_rfc_example() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn a_token_is_a_valid_verifier() {
        let token = random_token();
        assert_eq!(token.len(), 43);
        assert!(token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
        assert_ne!(token, random_token());
    }

    #[test]
    fn the_app_redirects_use_the_two_schemes() {
        assert_eq!(app_redirect_uri(false), "tech.futo.notes:/sign-in");
        assert_eq!(app_redirect_uri(true), "tech.futo.notes.dev:/sign-in");
        assert!(allowed_redirect(&app_redirect_uri(false)).is_ok());
        assert!(allowed_redirect(&app_redirect_uri(true)).is_ok());
    }

    #[test]
    fn the_loopback_redirect_is_allowed_and_uses_the_app_path() {
        assert_eq!(
            loopback_redirect_uri(49152),
            "http://127.0.0.1:49152/sign-in"
        );
        assert!(allowed_redirect(&loopback_redirect_uri(49152)).is_ok());
    }

    #[test]
    fn only_loopback_http_with_a_port_is_allowed_besides_the_app_schemes() {
        assert!(allowed_redirect("http://127.0.0.1:49152/sign-in").is_ok());
        assert!(allowed_redirect("http://[::1]:49152/sign-in").is_ok());
        for refused in [
            "http://127.0.0.1/sign-in",
            "http://localhost:49152/sign-in",
            "https://127.0.0.1:49152/sign-in",
            "http://192.168.1.2:49152/sign-in",
            "http://user@127.0.0.1:49152/sign-in",
            "tech.futo.notes:/sign-in#fragment",
            "com.example.other:/sign-in",
            "not a url",
        ] {
            assert!(allowed_redirect(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_redirect_must_reach_the_address_that_was_asked_for() {
        let asked = "http://127.0.0.1:49152/sign-in";
        let back = |url: &str| same_endpoint(&Url::parse(url).unwrap(), asked);
        assert!(back("http://127.0.0.1:49152/sign-in?code=c&state=s"));
        assert!(!back("http://127.0.0.1:49153/sign-in?code=c&state=s"));
        assert!(!back("http://127.0.0.1:49152/elsewhere?code=c&state=s"));
        assert!(same_endpoint(
            &Url::parse("tech.futo.notes:/sign-in?code=c&state=s").unwrap(),
            "tech.futo.notes:/sign-in"
        ));
        assert!(!same_endpoint(
            &Url::parse("tech.futo.notes.dev:/sign-in?code=c&state=s").unwrap(),
            "tech.futo.notes:/sign-in"
        ));
    }

    #[test]
    fn a_device_name_is_trimmed_and_cut_to_what_the_api_takes() {
        assert_eq!(device_name_for_server("  Pixel 9  "), Some("Pixel 9"));
        assert_eq!(device_name_for_server("   "), None);
        let long = "é".repeat(150);
        assert_eq!(
            device_name_for_server(&long).map(|name| name.chars().count()),
            Some(100)
        );
    }

    #[test]
    fn a_redirect_error_is_a_code_or_other() {
        assert_eq!(oauth_error_code("access_denied"), "access_denied");
        assert_eq!(oauth_error_code("Access <b>denied</b>"), "other");
        assert_eq!(oauth_error_code(""), "other");
        assert_eq!(oauth_error_code(&"a".repeat(65)), "other");
    }

    #[test]
    fn states_compare_whole() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"", b"a"));
    }
}
