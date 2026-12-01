//! Debug builds only: finishing a sign-in as a test user, in place of the
//! browser Puppet cannot drive.
//!
//! It walks the hosted test stack's sign-in exactly as a browser would, with a
//! cookie jar: the sign-in URL the app opened, then mock-oidc's
//! `/test/authorize?sub=` instead of its form (`docs/Hosted test stack.md` in
//! futo-notes-server), then the API's callback, and finally the app's own
//! loopback redirect, so the real listener completes the sign-in. Nothing here
//! calls `complete_sign_in` or touches a token.
//!
//! It refuses anything that is not a local test stack: every hop must stay on
//! loopback, which the real service never is, and the real service has no
//! `/test/authorize`. The module is not compiled into release builds at all
//! (`hosted_commands.rs`).

use std::collections::BTreeMap;
use std::time::Duration;

use url::{Host, Url};

/// Enough for start → authorize → callback → redirect, with room for a stack
/// that adds a hop.
const MAX_HOPS: usize = 8;

/// Follows `start_url` through mock-oidc as `sub` and delivers the redirect to
/// the app's listener. Blocking; run it off the async runtime.
pub(crate) fn finish(start_url: &str, sub: &str, email: Option<&str>) -> Result<(), String> {
    if sub.trim().is_empty() {
        return Err("a test sign-in needs a sub".into());
    }
    let tls = futo_notes_sync::bundled_roots_client_config().map_err(|error| error.to_string())?;
    let client = reqwest::blocking::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| error.to_string())?;
    let mut jar = BTreeMap::<String, String>::new();
    let mut url = parse_loopback(start_url)?;
    let mut rewrote = false;
    for _ in 0..MAX_HOPS {
        if !rewrote && url.path().ends_with("/authorize") && url.query().is_some() {
            url.set_path("/test/authorize");
            url.query_pairs_mut()
                .append_pair("sub", sub)
                .append_pair("email", email.unwrap_or(&format!("{sub}@example.test")))
                .append_pair("name", sub);
            rewrote = true;
        }
        let mut request = client.get(url.clone());
        if !jar.is_empty() {
            let cookies: Vec<String> = jar
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            request = request.header(reqwest::header::COOKIE, cookies.join("; "));
        }
        let response = request
            .send()
            .map_err(|error| format!("{}: {}", shown(&url), error.without_url()))?;
        for set_cookie in response.headers().get_all(reqwest::header::SET_COOKIE) {
            let Ok(set_cookie) = set_cookie.to_str() else {
                continue;
            };
            let pair = set_cookie.split(';').next().unwrap_or_default();
            if let Some((name, value)) = pair.split_once('=') {
                if value.trim().is_empty() {
                    jar.remove(name.trim());
                } else {
                    jar.insert(name.trim().to_owned(), value.trim().to_owned());
                }
            }
        }
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|location| location.to_str().ok())
                .ok_or_else(|| format!("{} redirected nowhere", shown(&url)))?;
            let next = url.join(location).map_err(|error| error.to_string())?;
            url = parse_loopback(next.as_str())?;
            continue;
        }
        if !status.is_success() {
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "{} answered {status}: {}",
                shown(&url),
                body.chars().take(300).collect::<String>()
            ));
        }
        if !rewrote {
            return Err("the sign-in URL never reached a test identity provider".into());
        }
        // The last hop was the app's own listener answering its page.
        return Ok(());
    }
    Err(format!("the sign-in took more than {MAX_HOPS} hops"))
}

/// A hop for an error message: origin and path, never the query, which on the
/// last two hops carries an authorization code.
fn shown(url: &Url) -> String {
    format!("{}{}", url.origin().ascii_serialization(), url.path())
}

/// The dev/prod guard: every hop is `http` on a loopback address.
fn parse_loopback(url: &str) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
    let loopback = match parsed.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    if parsed.scheme() == "http" && loopback {
        Ok(parsed)
    } else {
        Err(format!(
            "a test sign-in only runs against a local hosted test stack, not {}",
            parsed.origin().ascii_serialization()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_stack_is_followed() {
        assert!(parse_loopback("http://127.0.0.1:3225/api/auth/oidc/start").is_ok());
        assert!(parse_loopback("http://localhost:8292/authorize").is_ok());
        for refused in [
            "https://notes.futo.cloud/api/auth/oidc/start",
            "https://notes-staging.apps.futo.network/api/auth/oidc/start",
            "http://192.168.1.4:3225/api/auth/oidc/start",
            "https://127.0.0.1:3225/api/auth/oidc/start",
        ] {
            assert!(parse_loopback(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn an_error_names_the_hop_and_never_its_code() {
        let url = Url::parse("http://127.0.0.1:5/sign-in?code=secret&state=s").unwrap();
        assert_eq!(shown(&url), "http://127.0.0.1:5/sign-in");
    }

    #[test]
    fn the_real_service_is_refused_before_any_request() {
        let refused = finish(
            "https://notes.futo.cloud/api/auth/oidc/start?x=1",
            "someone",
            None,
        )
        .unwrap_err();
        assert!(refused.contains("local hosted test stack"), "{refused}");
    }
}
