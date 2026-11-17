//! The app's sign-in: the API's start, the provider's no-UI door, the API's
//! callback, and the code swap.

use base64::Engine as _;
use sha2::Digest as _;

use super::*;

/// The query of `url` with the given pairs appended, as a browser would get
/// it back from a `302`.
fn with_query(url: &str, pairs: &[(&str, &str)]) -> String {
    let mut url = url::Url::parse(url).expect("a URL the stub itself accepted");
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in pairs {
            query.append_pair(name, value);
        }
    }
    url.into()
}

/// The redirect addresses the API allows: the two app schemes, or loopback
/// `http` on an IP literal with a port.
fn allowed_redirect(uri: &str) -> bool {
    let Ok(url) = url::Url::parse(uri) else {
        return false;
    };
    if url.fragment().is_some() || !url.username().is_empty() {
        return false;
    }
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    matches!(url.scheme(), "tech.futo.notes" | "tech.futo.notes.dev")
        || (url.scheme() == "http" && loopback && url.port().is_some())
}

/// `GET /api/auth/oidc/start`, the provider's `/test/authorize`, the API's
/// callback, and `POST /api/auth/oidc/token`: the app's sign-in, in the
/// three hops a browser makes and the swap the app makes after.
pub(super) fn sign_in(
    state: &mut State,
    request: &Request,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
) -> Option<ResponseTemplate> {
    Some(match (method, path) {
        ("GET", "/api/auth/oidc/start") => {
            let redirect_uri = query.get("redirect_uri").cloned().unwrap_or_default();
            let challenge = query.get("code_challenge").cloned().unwrap_or_default();
            let reauthenticate = query.get("reauthenticate").map(String::as_str);
            if !allowed_redirect(&redirect_uri)
                || challenge.len() != 43
                || query.get("code_challenge_method").map(String::as_str) != Some("S256")
                || !matches!(reauthenticate, None | Some("true" | "false"))
            {
                return Some(hosted_error(400, "invalid_request"));
            }
            let flow = state.id("flow-");
            state.flows.insert(
                flow.clone(),
                Flow {
                    redirect_uri,
                    challenge,
                    app_state: query.get("state").cloned(),
                    reauthenticate: reauthenticate == Some("true"),
                },
            );
            redirect(&format!(
                "{}/authorize?client_id=notes&flow={flow}",
                state.base
            ))
        }

        // The mock provider's no-UI door. `auth_time` (Unix seconds) plays a
        // provider that remembers an old sign-in.
        ("GET", "/test/authorize") => {
            let Some(flow) = query
                .get("flow")
                .filter(|flow| state.flows.contains_key(*flow))
            else {
                return Some(json_response(400, json!({ "error": "unknown flow" })));
            };
            let user = match query.get("sub").map(String::as_str) {
                None | Some("") => return Some(json_response(400, json!({ "error": "no sub" }))),
                Some(sub) if sub == "other" || sub.ends_with("-other") => OTHER_USER,
                Some(_) => STANDIN_USER,
            };
            let auth_time = query
                .get("auth_time")
                .and_then(|seconds| seconds.parse::<i64>().ok())
                .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
                .unwrap_or_else(now);
            let code = state.id("provider-code-");
            state.provider_codes.insert(
                code.clone(),
                ProviderCode {
                    flow: flow.clone(),
                    user: user.to_owned(),
                    auth_time,
                },
            );
            redirect(&format!(
                "{}/api/auth/oidc/callback?state={flow}&code={code}",
                state.base
            ))
        }

        ("GET", "/api/auth/oidc/callback") => {
            let Some(flow) = query.get("state").and_then(|flow| state.flows.remove(flow)) else {
                return Some(hosted_error(400, "invalid_login_state"));
            };
            let Some(provider) = query
                .get("code")
                .and_then(|code| state.provider_codes.remove(code))
                .filter(|provider| query.get("state") == Some(&provider.flow))
            else {
                return Some(hosted_error(400, "invalid_login_state"));
            };
            let mut back = vec![];
            if flow.reauthenticate && now() - provider.auth_time > RECENT_SIGN_IN {
                back.push(("error", "reauthentication_required".to_owned()));
            } else {
                let code = state.id("app-code-");
                state.app_codes.insert(
                    code.clone(),
                    AppCode {
                        challenge: flow.challenge,
                        user: provider.user,
                        auth_time: provider.auth_time,
                    },
                );
                back.push(("code", code));
            }
            if let Some(app_state) = flow.app_state {
                back.push(("state", app_state));
            }
            let pairs: Vec<(&str, &str)> = back
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            redirect(&with_query(&flow.redirect_uri, &pairs))
        }

        ("POST", "/api/auth/oidc/token") => {
            let body = request.body_json::<serde_json::Value>().unwrap_or_default();
            let (Some(code), Some(verifier)) =
                (body["code"].as_str(), body["code_verifier"].as_str())
            else {
                return Some(hosted_error(400, "invalid_request"));
            };
            let device_name = match body.get("device_name") {
                None => None,
                Some(name) => match name.as_str().map(str::trim) {
                    Some(name) if !name.is_empty() && name.chars().count() <= 100 => {
                        Some(name.to_owned())
                    }
                    _ => return Some(hosted_error(400, "invalid_request")),
                },
            };
            // A wrong verifier spends the code, as on the server.
            let Some(grant) = state.app_codes.remove(code) else {
                return Some(hosted_error(400, "invalid_code"));
            };
            let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(sha2::Sha256::digest(verifier.as_bytes()));
            if challenge != grant.challenge {
                return Some(hosted_error(400, "code_verifier_mismatch"));
            }
            json_response(
                200,
                state.mint_session(&grant.user, device_name, grant.auth_time),
            )
        }
        _ => return None,
    })
}
