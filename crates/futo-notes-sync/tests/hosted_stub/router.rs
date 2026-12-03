//! The stub's API route table: sign-in, the account and its devices, billing,
//! the vault key, the pairing relay, and the test doors the real stack has.

use super::*;

mod account;
mod sign_in;

use account::{account, billing};
use sign_in::sign_in;

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}

fn rfc3339(at: time::OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .expect("format a time")
}

impl Respond for Router {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().expect("stub state");
        let method = request.method.as_str();
        let path = request.url.path().to_owned();
        let query: HashMap<_, _> = request.url.query_pairs().into_owned().collect();

        if let Some(response) = sign_in(&mut state, request, method, &path, &query) {
            return response;
        }
        if let Some(response) = regional::unauthenticated(&mut state, request, method, &path) {
            return response;
        }

        match (method, path.as_str()) {
            ("GET", "/") => {
                return json_response(
                    200,
                    json!({
                        "name": "futo-notes",
                        "version": "stub",
                        "auth_mode": "oidc",
                        "signup": "open",
                        "billing": true,
                        "blob_storage": "regional",
                        "mutation_ids": {
                            "supported": true,
                            "required": false,
                            "retention_days": 30,
                            "successful_create_outcomes": "durable",
                        },
                    }),
                )
            }
            // Completing the mock web checkout: the form is its URL's query,
            // posted as is. The provider's webhook entitles the account before
            // the page answers.
            ("POST", "/dev/billing/checkout") => {
                let form = String::from_utf8_lossy(&request.body).into_owned();
                let checkout = url::form_urlencoded::parse(form.as_bytes())
                    .find(|(name, _)| name == "checkout")
                    .map(|(_, value)| value.into_owned());
                if !checkout.is_some_and(|checkout| state.checkouts.contains(&checkout)) {
                    return not_found();
                }
                state.billing = Billing {
                    entitled: true,
                    status: Some("active"),
                    source: Some("web"),
                };
                return ResponseTemplate::new(200).set_body_string("Subscribed.");
            }
            _ => {}
        }

        let Some(token) = bearer(request).filter(|token| state.tokens.contains_key(token)) else {
            return invalid_session();
        };
        let user = state.tokens[&token].clone();
        if let Some(response) = account(&mut state, request, &token, method, &path) {
            return response;
        }
        if let Some(response) = billing(&mut state, request, &token, method, &path) {
            return response;
        }
        if (method, path.as_str()) == ("POST", "/api/auth/logout") {
            state.end_session(&token);
            return ResponseTemplate::new(204);
        }

        // Every sync route, the pairing relay included, is closed while a
        // deletion is pending.
        if let Some(refusal) = state.regional.pending_deletion() {
            return refusal;
        }

        match (method, path.as_str()) {
            ("GET", "/api/auth") => json_response(200, json!({ "user": State::user_json(&user) })),

            // One vault per account: idempotent, `201` the first time and
            // `200` with the same vault afterwards. Not gated.
            ("POST", "/api/collections") => {
                let (status, id) = match state.collection.clone() {
                    Some(id) => (200, id),
                    None => {
                        let id = state.id("collection-");
                        state.collection = Some(id.clone());
                        (201, id)
                    }
                };
                json_response(
                    status,
                    json!({ "collection": { "id": id, "current_version": "0" } }),
                )
            }

            ("GET", path) if path.starts_with("/api/collections/") && path.ends_with("/key") => {
                if state.collection.as_deref() != Some(collection_of(path)) {
                    return json_response(404, json!({ "error": "not found" }));
                }
                key_response(state.key.as_ref())
            }

            ("PUT", path) if path.starts_with("/api/collections/") && path.ends_with("/key") => {
                if state.collection.as_deref() != Some(collection_of(path)) {
                    return json_response(404, json!({ "error": "not found" }));
                }
                if !state.billing.entitled {
                    return subscription_required();
                }
                let Ok(sent) = request.body_json::<serde_json::Value>() else {
                    return json_response(400, json!({ "error": "invalid json" }));
                };
                match put_key(&mut state, &sent) {
                    Ok(()) => key_response(state.key.as_ref()),
                    Err(response) => *response,
                }
            }

            // ── The pairing relay ──
            //
            // Account-scoped and NOT entitlement-gated: a lapsed subscriber
            // still has to be able to set up a device to read.
            ("POST", "/api/pairings") => {
                let Ok(sent) = request.body_json::<serde_json::Value>() else {
                    return hosted_error(400, "invalid_request");
                };
                // Exactly these three and nothing else: the pairing code's
                // secret must never reach the relay, so a client that sent
                // any extra field fails every pairing scenario here.
                if !has_exactly(&sent, &["public_key", "device_name", "platform"]) {
                    return hosted_error(400, "invalid_request");
                }
                for field in ["public_key", "device_name", "platform"] {
                    match sent.get(field).and_then(serde_json::Value::as_str) {
                        Some(value) if !value.is_empty() && value.chars().count() <= 1024 => {}
                        _ => return hosted_error(400, "invalid_request"),
                    }
                }
                let id = uuid::Uuid::now_v7().to_string();
                let expires_at = now() + state.pairing_window;
                state.pairings.insert(
                    id.clone(),
                    Pairing {
                        owner: user,
                        ciphertext: None,
                        expires_at,
                    },
                );
                json_response(201, json!({ "id": id, "expires_at": rfc3339(expires_at) }))
            }

            // One key per pairing. A stranger's post is refused as 404 before
            // the pairing's state is consulted, so the 409 that tells the
            // owner "somebody already answered this" tells a stranger nothing.
            ("POST", path) if path.starts_with("/api/pairings/") && path.ends_with("/key") => {
                let id = path
                    .trim_start_matches("/api/pairings/")
                    .trim_end_matches("/key")
                    .to_owned();
                let Some(ciphertext) = request
                    .body_json::<serde_json::Value>()
                    .ok()
                    .filter(|sent| has_exactly(sent, &["ciphertext"]))
                    .and_then(|sent| sent["ciphertext"].as_str().map(str::to_owned))
                    .filter(|value| !value.is_empty() && value.chars().count() <= 1024)
                else {
                    return hosted_error(400, "invalid_request");
                };
                match state.pairings.get_mut(&id) {
                    Some(pairing) if pairing.owner == user && pairing.expires_at > now() => {
                        if pairing.ciphertext.is_some() {
                            return hosted_error(409, "pairing_already_keyed");
                        }
                        pairing.ciphertext = Some(ciphertext);
                        ResponseTemplate::new(204)
                    }
                    _ => not_found(),
                }
            }

            // Collecting spends the pairing: the poll that returns the
            // ciphertext deletes the row in the same breath.
            ("GET", path) if path.starts_with("/api/pairings/") => {
                let id = path.trim_start_matches("/api/pairings/").to_owned();
                match state.pairings.get(&id) {
                    Some(pairing) if pairing.owner == user && pairing.expires_at > now() => {
                        match pairing.ciphertext.clone() {
                            None => ResponseTemplate::new(202),
                            Some(ciphertext) => {
                                state.pairings.remove(&id);
                                json_response(200, json!({ "ciphertext": ciphertext }))
                            }
                        }
                    }
                    _ => not_found(),
                }
            }

            // Stub-only: the real relay's window is a fixed five minutes.
            ("POST", "/standin/pairing-window") => {
                let seconds = request
                    .body_json::<serde_json::Value>()
                    .ok()
                    .and_then(|body| body.get("seconds").and_then(serde_json::Value::as_u64))
                    .unwrap_or(300);
                state.pairing_window = Duration::from_secs(seconds);
                json_response(200, json!({ "status": "applied" }))
            }

            _ => regional::sync_route(&mut state, request, method, &path).unwrap_or_else(not_found),
        }
    }
}

/// Whether a JSON body is an object with exactly these keys.
fn has_exactly(sent: &serde_json::Value, fields: &[&str]) -> bool {
    sent.as_object().is_some_and(|object| {
        object.len() == fields.len() && fields.iter().all(|field| object.contains_key(*field))
    })
}
