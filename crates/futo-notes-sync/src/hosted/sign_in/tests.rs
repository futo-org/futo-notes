//! The sign-in's pure rules: PKCE, the redirect addresses, and what a
//! redirect may carry.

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
