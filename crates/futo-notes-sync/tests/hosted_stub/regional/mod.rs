//! The regional hosted contract (`futo-notes-server` `docs/openapi-hosted.yaml`
//! and `docs/openapi-storage.yaml`): storage tokens that rotate, a region with
//! its own storage service, objects claimed by receipt, and an account that
//! can be pending deletion.
//!
//! The API half answers on the stub's own server; the storage half is a
//! second server, the region's endpoint, so the client really does talk to two
//! hosts. Both share one state.
//!
//! Sign-in is OIDC-free for now: `POST /stub/sessions` hands back exactly what
//! the API's `POST /api/auth/oidc/token` would — a session token, the storage
//! refresh token bound to it, and the user. `POST /stub/faults` makes the next
//! answers fail the ways the contract says they can, and `GET /stub/inspect`
//! says what the server holds.

use std::collections::{HashMap, HashSet};

use serde_json::json;
use wiremock::{Request, ResponseTemplate};

use super::{bearer, json_response, State, STANDIN_EMAIL, STANDIN_USER};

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
    /// Forget every access token issued so far, as if they all expired.
    expire_access_tokens: bool,
}

#[derive(Default)]
pub struct Regional {
    storage_endpoint: String,
    region: Option<String>,
    /// Pending deletion: `(requested_at, purge_at)`.
    deletion: Option<(String, String)>,
    /// Refresh token → the session token it is bound to.
    refresh_tokens: HashMap<String, String>,
    /// Tokens whose replacement was handed out by an exchange of them.
    exchanged: HashSet<String>,
    exchanges: usize,
    access_tokens: HashMap<String, String>,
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
    faults: Faults,
}

/// A refresh token's replacement is derived from it, as on the server, so an
/// exchange whose answer was lost is answered the same way again.
fn successor(token: &str) -> String {
    format!("{token}'")
}

pub(super) fn hosted_error(status: u16, code: &str) -> ResponseTemplate {
    json_response(
        status,
        json!({ "statusCode": status, "code": code, "message": code, "requestId": "stub" }),
    )
}

/// The sync routes' own shape for a hosted-only refusal.
fn sync_refusal(status: u16, code: &str, error: &str) -> ResponseTemplate {
    json_response(status, json!({ "code": code, "error": error }))
}

fn pending_deletion() -> ResponseTemplate {
    sync_refusal(403, "account_pending_deletion", "account pending deletion")
}

/// An answer the server committed and the client never read whole.
fn lost() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_string("{\"lost")
}

fn count_down(counter: &mut usize) -> bool {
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

    fn account_json(&self) -> serde_json::Value {
        json!({
            "user": { "id": STANDIN_USER, "email": STANDIN_EMAIL, "name": "Stand-in Person" },
            "region": self.region.as_ref().map(|_| self.region_json()),
            "deletion": self.deletion.as_ref().map(|(requested_at, purge_at)| {
                json!({ "requested_at": requested_at, "purge_at": purge_at })
            }),
            "usage": { "collections": 1, "blobs": self.ledger.len(), "stored_bytes": 0 },
        })
    }

    fn mint_session(state: &mut State) -> serde_json::Value {
        let token = state.id("token-");
        let refresh = state.id("refresh-");
        state.tokens.insert(token.clone(), STANDIN_USER.to_owned());
        state
            .regional
            .refresh_tokens
            .insert(refresh.clone(), token.clone());
        json!({
            "token": token,
            "storage_refresh_token": refresh,
            "user": { "id": STANDIN_USER, "email": STANDIN_EMAIL, "name": "Stand-in Person" },
        })
    }

    /// `POST /api/storage/token`: rotation that survives a lost answer.
    fn exchange(state: &mut State, request: &Request) -> ResponseTemplate {
        let Some(presented) = request
            .body_json::<serde_json::Value>()
            .ok()
            .and_then(|body| body["refresh_token"].as_str().map(str::to_owned))
        else {
            return hosted_error(400, "invalid_request");
        };
        let regional = &mut state.regional;
        regional.exchanges += 1;
        let Some(session) = regional.refresh_tokens.get(&presented).cloned() else {
            return hosted_error(401, "refresh_token_invalid");
        };
        if regional.deletion.is_some() {
            return pending_deletion();
        }
        let replacement = successor(&presented);
        if regional.exchanged.contains(&replacement) {
            // The chain moved on past this token: theft. Sign the session out.
            regional.refresh_tokens.retain(|_, bound| bound != &session);
            state.tokens.remove(&session);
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
        regional
            .access_tokens
            .insert(access.clone(), STANDIN_USER.to_owned());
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
}

/// The regional routes on the API host. `None` hands the request to the
/// stub's older routes.
/// The stub's own controls, and the API routes that take no session.
fn unauthenticated(
    state: &mut State,
    request: &Request,
    method: &str,
    path: &str,
) -> Option<ResponseTemplate> {
    match (method, path) {
        ("POST", "/stub/sessions") => Some(json_response(200, Regional::mint_session(state))),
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
                }),
            ))
        }
        ("POST", "/api/storage/token") => Some(Regional::exchange(state, request)),
        ("GET", "/api/regions") => Some(json_response(200, json!([state.regional.region_json()]))),
        _ => None,
    }
}

/// `/api/account` and its region, deletion and restore.
fn account_route(regional: &mut Regional, method: &str, path: &str) -> Option<ResponseTemplate> {
    match (method, path) {
        ("GET", "/api/account") => Some(json_response(200, regional.account_json())),
        ("PUT", "/api/account/region") => {
            if regional.region.is_some() {
                return Some(hosted_error(409, "region_already_chosen"));
            }
            regional.region = Some(REGION.to_owned());
            Some(json_response(200, regional.account_json()))
        }
        ("DELETE", "/api/account") => {
            regional.deletion.get_or_insert_with(|| {
                (
                    "2026-11-17T00:00:00Z".to_owned(),
                    "2026-12-17T00:00:00Z".to_owned(),
                )
            });
            Some(json_response(200, regional.account_json()))
        }
        ("POST", "/api/account/restore") => {
            regional.deletion = None;
            Some(json_response(200, regional.account_json()))
        }
        _ => None,
    }
}

pub fn route(state: &mut State, request: &Request) -> Option<ResponseTemplate> {
    let method = request.method.as_str();
    let path = request.url.path().to_owned();
    let account = bearer(request).and_then(|token| state.tokens.get(&token).cloned());

    if let Some(response) = unauthenticated(state, request, method, &path) {
        return Some(response);
    }
    // Everything below needs a session.
    account.as_ref()?;
    if let Some(response) = account_route(&mut state.regional, method, &path) {
        return Some(response);
    }
    let regional = &mut state.regional;

    // The sync routes, closed while a deletion is pending (logout excepted).
    let sync_route = path == "/api/auth"
        || path == "/api/sync/events"
        || path.starts_with("/api/collections")
        || path.starts_with("/api/pairings");
    if sync_route && regional.deletion.is_some() {
        return Some(pending_deletion());
    }

    if path == "/api/sync/events" {
        return Some(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string("event: ready\ndata: {}\n\n"),
        );
    }

    let collection = state.collection.clone()?;
    let rest = path.strip_prefix(&format!("/api/collections/{collection}/"))?;
    let regional = &mut state.regional;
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
        ("POST", "objects") => regional.create(request),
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
            regional.update(rest.trim_start_matches("objects/"), request)
        }
        ("DELETE", rest) if rest.starts_with("objects/") => {
            regional.delete(rest.trim_start_matches("objects/"))
        }
        _ => return None,
    };
    Some(response)
}
