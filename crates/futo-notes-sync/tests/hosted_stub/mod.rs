//! An in-test stand-in for the hosted service.
//!
//! It exists because CI has no Go toolchain and `scripts/sync-server-pin.json`
//! downloads *released* server binaries that predate the hosted service, so
//! until the pin moves to the hosted test stack this is the only hosted server
//! a CI run can reach. `tests/hosted_stack.rs` runs the same scenarios against
//! the real stack when one is up.
//!
//! It answers the hosted contract (`futo-notes-server` `docs/openapi-hosted.yaml`
//! and `docs/openapi-storage.yaml`) as far as a scenario can observe it, and the
//! two test doors the real stack has: the mock identity provider's
//! `/test/authorize?sub=`, and the mock web checkout and billing events under
//! `/dev/billing`. One account lives here; every `sub` signs in to it except
//! `other` and any `…-other`, which are a second account that exists so a
//! scenario can prove one account cannot reach another's pairing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

mod regional;
mod router;

/// The account every `sub` but `other` signs in to.
pub const STANDIN_EMAIL: &str = "person@standin.test";
const STANDIN_USER: &str = "01a0a6a5-d217-736a-8116-d2ad1914f788";
const OTHER_USER: &str = "01a0a6a5-d217-736a-8116-d2ad1914f789";
const OTHER_EMAIL: &str = "somebody-else@standin.test";

/// `DELETE /api/account` needs a sign-in this recent, as on the server.
const RECENT_SIGN_IN: Duration = Duration::from_secs(10 * 60);

/// One open pairing on the relay.
struct Pairing {
    /// Which account opened it. A pairing another account asks about is a
    /// `404`, byte for byte the one an unknown id gets.
    owner: String,
    /// Set by the one `POST .../key` this pairing accepts.
    ciphertext: Option<String>,
    /// Enforced when the row is read, exactly as the real relay does.
    expires_at: time::OffsetDateTime,
}

/// A signed-in device.
struct Session {
    id: String,
    user: String,
    device_name: Option<String>,
    /// When the identity provider last made the person sign in.
    auth_time: time::OffsetDateTime,
}

/// A sign-in started at `/api/auth/oidc/start`, waiting for the provider.
struct Flow {
    redirect_uri: String,
    challenge: String,
    app_state: Option<String>,
    reauthenticate: bool,
}

/// The provider's code, on its way back to the API's callback.
struct ProviderCode {
    flow: String,
    user: String,
    auth_time: time::OffsetDateTime,
}

/// The app's one-time code, for `POST /api/auth/oidc/token`.
struct AppCode {
    challenge: String,
    user: String,
    auth_time: time::OffsetDateTime,
}

/// The account's subscription.
#[derive(Default)]
struct Billing {
    entitled: bool,
    status: Option<&'static str>,
    source: Option<&'static str>,
}

struct State {
    base: String,
    next: u64,
    /// Session token → the account it signs in as.
    tokens: HashMap<String, String>,
    /// Session token → its device row.
    sessions: HashMap<String, Session>,
    flows: HashMap<String, Flow>,
    provider_codes: HashMap<String, ProviderCode>,
    app_codes: HashMap<String, AppCode>,
    pairings: HashMap<String, Pairing>,
    /// How long a pairing this stub opens lives. Five minutes like the real
    /// relay; `/standin/pairing-window` shortens it so the expiry scenario
    /// does not have to wait out a real one.
    pairing_window: Duration,
    checkouts: Vec<String>,
    billing: Billing,
    /// One vault per account (`POST /api/collections` is idempotent), so one
    /// id and at most one key material.
    collection: Option<String>,
    key: Option<serde_json::Value>,
    regional: regional::Regional,
}

impl State {
    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next)
    }

    fn billing_json(&self) -> serde_json::Value {
        json!({
            "entitled": self.billing.entitled,
            "status": self.billing.status,
            "source": self.billing.source,
            "product_id": self.billing.source.map(|_| "futo.notes.sync.monthly"),
            "expires_at": self.billing.status.map(|_| "2999-01-01T00:00:00Z"),
            "grace_until": serde_json::Value::Null,
            "will_renew": self.billing.entitled,
            "store_account_token": "0195d2b4-7c3a-7cc0-8000-000000000001",
            "rails": { "web": true, "app_store": true, "play": true },
        })
    }

    fn user_json(user: &str) -> serde_json::Value {
        if user == OTHER_USER {
            json!({ "id": OTHER_USER, "email": OTHER_EMAIL, "name": "Somebody Else" })
        } else {
            json!({ "id": STANDIN_USER, "email": STANDIN_EMAIL, "name": "Stand-in Person" })
        }
    }

    /// Mints a session and the storage refresh token bound to it.
    fn mint_session(
        &mut self,
        user: &str,
        device_name: Option<String>,
        auth_time: time::OffsetDateTime,
    ) -> serde_json::Value {
        let token = self.id("token-");
        let refresh = self.id("refresh-");
        let id = uuid::Uuid::now_v7().to_string();
        self.tokens.insert(token.clone(), user.to_owned());
        self.sessions.insert(
            token.clone(),
            Session {
                id,
                user: user.to_owned(),
                device_name,
                auth_time,
            },
        );
        self.regional
            .refresh_tokens
            .insert(refresh.clone(), token.clone());
        json!({
            "token": token,
            "storage_refresh_token": refresh,
            "user": Self::user_json(user),
        })
    }

    /// Signs a session out, with the storage refresh tokens bound to it.
    fn end_session(&mut self, token: &str) {
        self.tokens.remove(token);
        self.sessions.remove(token);
        self.regional
            .refresh_tokens
            .retain(|_, bound| bound != token);
    }
}

/// A running stub: the API, and its one region's storage service. Dropping it
/// stops both.
pub struct HostedStub {
    server: MockServer,
    _storage: MockServer,
}

impl HostedStub {
    pub async fn start() -> Self {
        let server = MockServer::start().await;
        let storage = MockServer::start().await;
        let state = Arc::new(Mutex::new(State {
            base: server.uri().trim_end_matches('/').to_owned(),
            next: 0,
            tokens: HashMap::new(),
            sessions: HashMap::new(),
            flows: HashMap::new(),
            provider_codes: HashMap::new(),
            app_codes: HashMap::new(),
            pairings: HashMap::new(),
            pairing_window: Duration::from_secs(300),
            checkouts: Vec::new(),
            billing: Billing::default(),
            collection: None,
            key: None,
            regional: regional::Regional::new(&storage.uri()),
        }));
        Mock::given(wiremock::matchers::any())
            .respond_with(regional::StorageRouter(Arc::clone(&state)))
            .mount(&storage)
            .await;
        Mock::given(wiremock::matchers::any())
            .respond_with(Router(state))
            .mount(&server)
            .await;
        Self {
            server,
            _storage: storage,
        }
    }

    pub fn url(&self) -> String {
        self.server.uri().trim_end_matches('/').to_owned()
    }
}

struct Router(Arc<Mutex<State>>);

fn json_response(status: u16, body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(body)
}

/// The hosted routes' own refusal shape.
fn hosted_error(status: u16, code: &str) -> ResponseTemplate {
    json_response(
        status,
        json!({ "statusCode": status, "code": code, "message": code, "requestId": "stub" }),
    )
}

fn not_found() -> ResponseTemplate {
    hosted_error(404, "not_found")
}

fn redirect(location: &str) -> ResponseTemplate {
    ResponseTemplate::new(302).insert_header("location", location)
}

/// The refusal an entitlement-gated write gets from an account that may not
/// write, byte for byte the server's.
fn subscription_required() -> ResponseTemplate {
    json_response(
        402,
        json!({ "code": "subscription_required", "error": "subscription required" }),
    )
}

/// `GET .../key` answers the recovery envelope only when one is stored.
fn key_response(stored: Option<&serde_json::Value>) -> ResponseTemplate {
    json_response(200, json!({ "key": stored }))
}

/// The server's own refusal for a token it does not accept, `code` and all.
fn invalid_session() -> ResponseTemplate {
    ResponseTemplate::new(401)
        .insert_header(
            "www-authenticate",
            r#"Bearer realm="futo-notes", error="invalid_token""#,
        )
        .set_body_json(json!({
            "code": "invalid_session",
            "error": "session expired or invalid",
        }))
}

fn bearer(request: &Request) -> Option<String> {
    request
        .headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::to_owned)
}

/// The id out of `/api/collections/{id}/key`.
fn collection_of(path: &str) -> &str {
    path.trim_start_matches("/api/collections/")
        .trim_end_matches("/key")
}

/// The fields a hosted key `PUT` may carry. Anything else is refused rather
/// than dropped, as on the server, so a client never believes part of an
/// envelope was saved when it was not.
const KEY_FIELDS: [&str; 7] = [
    "key_salt",
    "key_kdf",
    "encrypted_vault_key",
    "previous_key_updated_at",
    "recovery_key_salt",
    "recovery_key_kdf",
    "recovery_encrypted_vault_key",
];

/// Stores what a `PUT` sent, holding the server's rules: unknown fields are
/// refused, the three recovery fields arrive together or not at all, and the
/// write replaces both envelopes rather than patching one.
///
/// A claim carrying no revision token never overwrites: it answers with the
/// authoritative material, which is the one already stored. A re-wrap carries
/// `previous_key_updated_at` and lands only if it still matches.
fn put_key(state: &mut State, sent: &serde_json::Value) -> Result<(), Box<ResponseTemplate>> {
    let invalid = |reason: &str| {
        Box::new(json_response(
            400,
            json!({ "code": "invalid_request", "error": reason }),
        ))
    };
    let Some(fields) = sent.as_object() else {
        return Err(invalid("invalid json"));
    };
    if let Some(unknown) = fields
        .keys()
        .find(|field| !KEY_FIELDS.contains(&field.as_str()))
    {
        return Err(invalid(&format!("unknown field \"{unknown}\"")));
    }
    let present = |field: &str| sent.get(field).is_some_and(|value| !value.is_null());
    let recovery = [
        "recovery_key_salt",
        "recovery_key_kdf",
        "recovery_encrypted_vault_key",
    ]
    .into_iter()
    .filter(|field| present(field))
    .count();
    if recovery != 0 && recovery != 3 {
        return Err(invalid(
            "the recovery envelope needs all three fields or none",
        ));
    }
    for field in ["key_salt", "key_kdf", "encrypted_vault_key"] {
        if !present(field) {
            return Err(Box::new(json_response(
                400,
                json!({ "error": format!("{field} is required") }),
            )));
        }
    }

    let previous = sent
        .get("previous_key_updated_at")
        .and_then(serde_json::Value::as_str);
    let stored = state
        .key
        .as_ref()
        .and_then(|key| key.get("key_updated_at"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    match (previous, stored.as_deref()) {
        // A first claim against material that already exists is not a
        // conflict: the winner's key is never overwritten.
        (None, Some(_)) => return Ok(()),
        (Some(sent), current) if Some(sent) != current => {
            return Err(Box::new(json_response(
                409,
                json!({ "error": "key conflict", "currentKey": state.key }),
            )))
        }
        _ => {}
    }

    state.next += 1;
    let revision = format!("2026-09-15T00:00:0{}Z", state.next % 10);
    let mut key = json!({});
    for field in KEY_FIELDS {
        if field != "previous_key_updated_at" && present(field) {
            key[field] = sent[field].clone();
        }
    }
    key["key_updated_at"] = json!(revision);
    state.key = Some(key);
    Ok(())
}
