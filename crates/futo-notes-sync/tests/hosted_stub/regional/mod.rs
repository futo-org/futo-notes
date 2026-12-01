//! The regional half of the hosted contract: storage tokens that rotate, a
//! region with its own storage service, objects claimed by receipt (one at a
//! time or in a batch), and an account that can be pending deletion.
//!
//! The API half answers on the stub's own server; the storage half is a
//! second server, the region's endpoint, so the client really does talk to two
//! hosts. Both share one state. `POST /stub/faults` makes the next answers
//! fail the ways the contract says they can, and `GET /stub/inspect` says what
//! the server holds.

use std::collections::{HashMap, HashSet};

use serde_json::json;
use wiremock::{Request, ResponseTemplate};

use super::{hosted_error, json_response, subscription_required, State};

mod objects;
mod storage;

use objects::Object;
pub use storage::StorageRouter;

pub const REGION: &str = "us-east";

/// What the next answers do instead of the ordinary thing. Each counts down.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Faults {
    /// Exchanges that commit the rotation and then lose the answer.
    lose_exchange_answers: usize,
    /// Creates that commit and then lose the answer.
    lose_create_answers: usize,
    /// Claims refused `409 receipt_used`, recorded against the Mutation-Id.
    receipt_used: usize,
    /// Claims refused `400 receipt_expired`, recorded against nothing.
    receipt_expired: usize,
    /// Restores refused `409 purge_started`.
    pub(super) purge_started: usize,
    /// Forget every access token issued so far, as if they all expired.
    expire_access_tokens: bool,
}

/// An access token storage honours.
struct Access {
    user: String,
    /// `blobs`, or `blobs.read` for an account without a subscription.
    writes: bool,
}

#[derive(Default)]
pub struct Regional {
    storage_endpoint: String,
    pub(super) region: Option<String>,
    /// Pending deletion: `(requested_at, purge_at)`.
    pub(super) deletion: Option<(String, String)>,
    /// Refresh token → the session token it is bound to.
    pub(super) refresh_tokens: HashMap<String, String>,
    /// Tokens whose replacement was handed out by an exchange of them.
    exchanged: HashSet<String>,
    exchanges: usize,
    access_tokens: HashMap<String, Access>,
    blobs: HashMap<String, Vec<u8>>,
    /// Receipt → `(key, size)`.
    receipts: HashMap<String, (String, u64)>,
    /// Keys an object has claimed: the receipt ledger.
    ledger: HashSet<String>,
    objects: Vec<Object>,
    collection_version: u64,
    /// Mutation-Id → the answer it got, replayed on a retry.
    recorded: HashMap<String, (u16, serde_json::Value)>,
    claims: Vec<String>,
    /// How many batch claims and batch uploads arrived.
    batch_claims: usize,
    batch_uploads: usize,
    pub(super) faults: Faults,
}

/// A refresh token's replacement is derived from it, as on the server, so an
/// exchange whose answer was lost is answered the same way again.
fn successor(token: &str) -> String {
    format!("{token}'")
}

/// An answer the server committed and the client never read whole.
fn lost() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_string("{\"lost")
}

pub(super) fn count_down(counter: &mut usize) -> bool {
    let hit = *counter > 0;
    *counter = counter.saturating_sub(1);
    hit
}

impl Regional {
    pub fn new(storage_endpoint: &str) -> Self {
        Self {
            storage_endpoint: storage_endpoint.trim_end_matches('/').to_owned(),
            ..Default::default()
        }
    }

    fn region_json(&self) -> serde_json::Value {
        json!({
            "id": REGION,
            "name": "US East",
            "description": "Virginia",
            "endpoint": self.storage_endpoint,
        })
    }

    pub(super) fn account_json(&self, user: &str) -> serde_json::Value {
        json!({
            "user": State::user_json(user),
            "sub": format!("oidc-{user}"),
            "region": self.region.as_ref().map(|_| self.region_json()),
            "deletion": self.deletion.as_ref().map(|(requested_at, purge_at)| {
                json!({ "requested_at": requested_at, "purge_at": purge_at })
            }),
            "usage": { "collections": 1, "blobs": self.ledger.len(), "stored_bytes": 0 },
        })
    }

    /// The `403` every sync route answers while a deletion is pending, in the
    /// sync shape and with the purge date.
    pub(super) fn pending_deletion(&self) -> Option<ResponseTemplate> {
        self.deletion.as_ref().map(|(_, purge_at)| {
            json_response(
                403,
                json!({
                    "code": "account_pending_deletion",
                    "error": "account pending deletion",
                    "purge_at": purge_at,
                }),
            )
        })
    }
}

/// `POST /api/storage/token`: rotation that survives a lost answer, and a
/// read-only token for an account without a subscription.
fn exchange(state: &mut State, request: &Request) -> ResponseTemplate {
    let Some(presented) = request
        .body_json::<serde_json::Value>()
        .ok()
        .and_then(|body| body["refresh_token"].as_str().map(str::to_owned))
    else {
        return hosted_error(400, "invalid_request");
    };
    let writes = state.billing.entitled;
    let regional = &mut state.regional;
    regional.exchanges += 1;
    let Some(session) = regional.refresh_tokens.get(&presented).cloned() else {
        return hosted_error(401, "refresh_token_invalid");
    };
    if let Some(refusal) = regional.pending_deletion() {
        return refusal;
    }
    let replacement = successor(&presented);
    if regional.exchanged.contains(&replacement) {
        // The chain moved on past this token: theft. Sign the session out.
        state.end_session(&session);
        return hosted_error(401, "refresh_token_reused");
    }
    if regional.region.is_none() {
        return hosted_error(409, "region_required");
    }
    // Exchanging a token spends its predecessor's replacement.
    regional.exchanged.insert(presented.clone());
    regional
        .refresh_tokens
        .insert(replacement.clone(), session.clone());
    let access = format!("access-{}-{}", regional.exchanges, presented);
    let user = state.tokens.get(&session).cloned().unwrap_or_default();
    let regional = &mut state.regional;
    regional
        .access_tokens
        .insert(access.clone(), Access { user, writes });
    if count_down(&mut regional.faults.lose_exchange_answers) {
        return lost();
    }
    json_response(
        200,
        json!({
            "access_token": access,
            "expires_at": "2999-01-01T00:00:00Z",
            "refresh_token": replacement,
            "region": { "id": REGION, "endpoint": regional.storage_endpoint },
        }),
    )
}

/// The stub's own controls, and the API routes that take no session.
pub(super) fn unauthenticated(
    state: &mut State,
    request: &Request,
    method: &str,
    path: &str,
) -> Option<ResponseTemplate> {
    match (method, path) {
        ("POST", "/stub/faults") => {
            let faults = request.body_json::<Faults>().unwrap_or_default();
            if faults.expire_access_tokens {
                state.regional.access_tokens.clear();
            }
            state.regional.faults = faults;
            Some(json_response(200, json!({ "status": "applied" })))
        }
        ("GET", "/stub/inspect") => {
            let regional = &state.regional;
            Some(json_response(
                200,
                json!({
                    "exchanges": regional.exchanges,
                    "objects": regional.objects.iter().filter(|o| !o.deleted).count(),
                    "blobs": regional.blobs.len(),
                    "claims": regional.claims,
                    "batch_claims": regional.batch_claims,
                    "batch_uploads": regional.batch_uploads,
                    "sessions": state.sessions.len(),
                    "device_names": state
                        .sessions
                        .values()
                        .map(|session| session.device_name.clone())
                        .collect::<Vec<_>>(),
                }),
            ))
        }
        ("POST", "/api/storage/token") => Some(exchange(state, request)),
        ("GET", "/api/regions") => Some(json_response(200, json!([state.regional.region_json()]))),
        _ => None,
    }
}

/// The object routes of the account's collection. Writes need a subscription.
pub(super) fn sync_route(
    state: &mut State,
    request: &Request,
    method: &str,
    path: &str,
) -> Option<ResponseTemplate> {
    let collection = state.collection.clone()?;
    let rest = path.strip_prefix(&format!("/api/collections/{collection}/"))?;
    let entitled = state.billing.entitled;
    let regional = &mut state.regional;
    let write = method != "GET";
    if write && !entitled && !rest.starts_with("create-mutations/") {
        return Some(subscription_required());
    }
    let response = match (method, rest) {
        ("GET", "objects") => {
            let since = request
                .url
                .query_pairs()
                .find(|(name, _)| name == "sinceVersion")
                .and_then(|(_, value)| value.parse::<u64>().ok())
                .unwrap_or(0);
            let objects = regional
                .objects
                .iter()
                .filter(|object| object.change_seq > since)
                .map(Object::json)
                .collect::<Vec<_>>();
            json_response(200, json!({ "objects": objects }))
        }
        ("POST", "objects") => {
            let mid = request
                .headers
                .get("mutation-id")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            let receipt = receipt_of(request);
            let (status, body) = regional.create(&mid, &receipt);
            if status == 201 && count_down(&mut regional.faults.lose_create_answers) {
                return Some(lost());
            }
            json_response(status, body)
        }
        ("POST", "objects/batch") => regional.claim_batch(request),
        (_, rest) if rest.starts_with("blob-objects") => {
            json_response(404, json!({ "error": "not found" }))
        }
        ("GET", rest) if rest.starts_with("create-mutations/") => {
            let mid = rest.trim_start_matches("create-mutations/");
            match regional.recorded.get(mid) {
                Some((201, body)) => json_response(200, body.clone()),
                _ => json_response(404, json!({ "error": "not found" })),
            }
        }
        ("GET", rest) if rest.starts_with("objects/") => {
            let id = rest.trim_start_matches("objects/");
            match regional.objects.iter().find(|object| object.id == id) {
                Some(object) => json_response(200, json!({ "object": object.json() })),
                None => json_response(404, json!({ "error": "not found" })),
            }
        }
        ("PUT", rest) if rest.starts_with("objects/") => {
            let version = request
                .body_json::<serde_json::Value>()
                .ok()
                .and_then(|body| body["version"].as_u64())
                .unwrap_or(0);
            let (status, body) = regional.update(
                rest.trim_start_matches("objects/"),
                version,
                &receipt_of(request),
            );
            json_response(status, body)
        }
        ("DELETE", rest) if rest.starts_with("objects/") => {
            regional.delete(rest.trim_start_matches("objects/"))
        }
        _ => return None,
    };
    Some(response)
}

fn receipt_of(request: &Request) -> String {
    request
        .body_json::<serde_json::Value>()
        .ok()
        .and_then(|body| body["receipt"].as_str().map(str::to_owned))
        .unwrap_or_default()
}
