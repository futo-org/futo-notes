//! The account, its devices, and billing.

use super::*;

/// The account, its region, deletion, restore and devices. These answer
/// while a deletion is pending.
pub(super) fn account(
    state: &mut State,
    request: &Request,
    token: &str,
    method: &str,
    path: &str,
) -> Option<ResponseTemplate> {
    let user = state.tokens.get(token).cloned()?;
    Some(match (method, path) {
        ("GET", "/api/account") => json_response(200, state.regional.account_json(&user)),
        ("PUT", "/api/account/region") => {
            let wanted = request
                .body_json::<serde_json::Value>()
                .ok()
                .and_then(|body| body["region_id"].as_str().map(str::to_owned));
            if wanted.as_deref() != Some(regional::REGION) {
                return Some(hosted_error(400, "invalid_request"));
            }
            if state.regional.region.is_some() {
                return Some(hosted_error(409, "region_already_chosen"));
            }
            state.regional.region = Some(regional::REGION.to_owned());
            json_response(200, state.regional.account_json(&user))
        }
        ("DELETE", "/api/account") => {
            let recent = state
                .sessions
                .get(token)
                .is_some_and(|session| now() - session.auth_time <= RECENT_SIGN_IN);
            if !recent {
                return Some(hosted_error(403, "reauthentication_required"));
            }
            if state.regional.deletion.is_none() {
                let requested = now();
                state.regional.deletion = Some((
                    rfc3339(requested),
                    rfc3339(requested + Duration::from_secs(30 * 24 * 3600)),
                ));
            }
            // Every other session of the account is signed out.
            let others: Vec<String> = state
                .sessions
                .iter()
                .filter(|(other, session)| *other != token && session.user == user)
                .map(|(other, _)| other.clone())
                .collect();
            for other in others {
                state.end_session(&other);
            }
            json_response(200, state.regional.account_json(&user))
        }
        ("POST", "/api/account/restore") => {
            if regional::count_down(&mut state.regional.faults.purge_started) {
                return Some(hosted_error(409, "purge_started"));
            }
            state.regional.deletion = None;
            json_response(200, state.regional.account_json(&user))
        }
        ("GET", "/api/sessions") => {
            let sessions: Vec<serde_json::Value> = state
                .sessions
                .iter()
                .filter(|(_, session)| session.user == user)
                .map(|(other, session)| {
                    json!({
                        "id": session.id,
                        "kind": "device",
                        "access": "full",
                        "ip": null,
                        "created_at": rfc3339(session.auth_time),
                        "last_used_at": rfc3339(now()),
                        "expires_at": rfc3339(now() + Duration::from_secs(90 * 24 * 3600)),
                        "user_agent": "futo-notes-sync tests",
                        "device_name": session.device_name,
                        "current": other == token,
                    })
                })
                .collect();
            json_response(200, json!({ "sessions": sessions }))
        }
        ("DELETE", path) if path.starts_with("/api/sessions/") => {
            let id = path.trim_start_matches("/api/sessions/");
            let Some(revoked) = state
                .sessions
                .iter()
                .find(|(_, session)| session.id == id && session.user == user)
                .map(|(revoked, _)| revoked.clone())
            else {
                return Some(not_found());
            };
            state.end_session(&revoked);
            ResponseTemplate::new(204)
        }
        _ => return None,
    })
}

/// Billing, which is never refused for a lapse or a pending deletion.
pub(super) fn billing(
    state: &mut State,
    request: &Request,
    token: &str,
    method: &str,
    path: &str,
) -> Option<ResponseTemplate> {
    state.tokens.get(token)?;
    let body = || request.body_json::<serde_json::Value>().unwrap_or_default();
    Some(match (method, path) {
        ("GET", "/api/billing") => json_response(200, state.billing_json()),
        ("POST", "/api/billing/checkout") => {
            if state.billing.entitled {
                return Some(hosted_error(409, "already_subscribed"));
            }
            let checkout = state.id("checkout-");
            let url = format!("{}/dev/billing/checkout?checkout={checkout}", state.base);
            state.checkouts.push(checkout);
            json_response(200, json!({ "url": url }))
        }
        ("GET", "/api/billing/portal") => match state.billing.source {
            Some("app_store" | "play") => hosted_error(409, "managed_by_store"),
            _ => {
                let portal = state.id("portal-");
                json_response(
                    200,
                    json!({ "url": format!("{}/dev/billing/portal?portal={portal}", state.base) }),
                )
            }
        },
        // A store purchase the stub's pretend store vouches for: anything but
        // `bogus`, which it does not, and `owned-elsewhere`, which belongs to
        // another FUTO account.
        ("POST", "/api/billing/app-store/transactions" | "/api/billing/play/purchases") => {
            let body = body();
            let (submitted, source) = if path.ends_with("transactions") {
                (body["signed_transaction"].as_str(), "app_store")
            } else {
                (body["purchase_token"].as_str(), "play")
            };
            match submitted {
                None | Some("") => hosted_error(400, "invalid_request"),
                Some("bogus") => hosted_error(400, "invalid_purchase"),
                Some("owned-elsewhere") => hosted_error(409, "store_subscription_owned_elsewhere"),
                Some(_) => {
                    state.billing = Billing {
                        entitled: true,
                        status: Some("active"),
                        source: Some(source),
                    };
                    json_response(200, state.billing_json())
                }
            }
        }
        // The `/dev` panel's lapse, which the real stack serves as well.
        ("POST", "/dev/billing/events/lapse") => {
            state.billing.entitled = false;
            state.billing.status = Some("expired");
            json_response(200, json!({ "status": "applied" }))
        }
        _ => return None,
    })
}
