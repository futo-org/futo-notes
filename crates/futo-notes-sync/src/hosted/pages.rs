//! The two account pages the hosted server serves for the browser this app
//! signs in with: signing that browser out of the FUTO account, and managing
//! the FUTO account.
//!
//! FUTO accounts live with an identity provider that has no logout endpoint,
//! so signing out of the app leaves the browser signed in to the account.
//! These pages, under the hosted server's own address, load the provider's
//! script and end that session (`/account/sign-out`) or open its account
//! screen (`/account`). A shell opens them in the same browser it signs in
//! with, so they reach the same cookies; neither carries a credential.
//!
//! Each may send the browser back to the app afterwards. The address is the
//! app's own scheme on [`RETURN_PATH`] — not the sign-in's path, so a phone
//! can tell "the page is done" from a sign-in redirect it must complete — or
//! nothing, where the shell has no way to catch it (desktop): the page then
//! simply says it is done.

use url::Url;

use super::sign_in::{allowed_redirect, DEV_REDIRECT_SCHEME, RELEASE_REDIRECT_SCHEME};
use super::{HostedError, HostedSetup};

/// The path a page returns to the app on, after the scheme.
const RETURN_PATH: &str = "/return";

/// Where an account page sends the browser back to on a phone:
/// `tech.futo.notes:/return`, or the `.dev` scheme for a dev build. The
/// scheme is the sign-in's, so the same auth sheet or redirect activity
/// catches it; the path says there is nothing to complete.
pub fn app_return_uri(dev_build: bool) -> String {
    let scheme = if dev_build {
        DEV_REDIRECT_SCHEME
    } else {
        RELEASE_REDIRECT_SCHEME
    };
    format!("{scheme}:{RETURN_PATH}")
}

impl HostedSetup {
    /// The page that signs this browser out of the FUTO account
    /// (`GET /account/sign-out`). Open it after [`HostedSetup::sign_out`];
    /// whether it loads changes nothing about this device, which is already
    /// signed out.
    ///
    /// `redirect_uri` is where the page sends the browser once done:
    /// [`app_return_uri`] on a phone, `None` where nothing would catch it.
    pub fn signed_out_page(&self, redirect_uri: Option<&str>) -> Result<String, HostedError> {
        self.page("/account/sign-out", &[], redirect_uri)
    }

    /// The page that opens the FUTO account's own management screen
    /// (`GET /account`) for `sub`, the account's identity-provider subject
    /// ([`super::Account::sub`]). The page refuses a browser signed in to any
    /// other account. `redirect_uri` is as for
    /// [`HostedSetup::signed_out_page`]: where its Done button goes.
    pub fn account_page(
        &self,
        sub: &str,
        redirect_uri: Option<&str>,
    ) -> Result<String, HostedError> {
        self.page("/account", &[("sub", sub)], redirect_uri)
    }

    fn page(
        &self,
        path: &str,
        query: &[(&str, &str)],
        redirect_uri: Option<&str>,
    ) -> Result<String, HostedError> {
        let mut url = Url::parse(&format!("{}{path}", self.server_url()))
            .map_err(|error| HostedError::Network(format!("invalid server URL: {error}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            for (name, value) in query {
                pairs.append_pair(name, value);
            }
            if let Some(redirect) = redirect_uri {
                pairs.append_pair("redirect_uri", allowed_redirect(redirect)?.as_str());
            }
        }
        // `query_pairs_mut` leaves an empty `?` behind when nothing was added.
        if url.query() == Some("") {
            url.set_query(None);
        }
        Ok(url.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> HostedSetup {
        HostedSetup::at("https://notes.example/").unwrap()
    }

    #[test]
    fn the_return_address_is_the_app_scheme_on_its_own_path() {
        assert_eq!(app_return_uri(false), "tech.futo.notes:/return");
        assert_eq!(app_return_uri(true), "tech.futo.notes.dev:/return");
        assert!(allowed_redirect(&app_return_uri(false)).is_ok());
        assert!(allowed_redirect(&app_return_uri(true)).is_ok());
    }

    #[test]
    fn the_sign_out_page_is_on_the_hosted_server() {
        assert_eq!(
            setup().signed_out_page(None).unwrap(),
            "https://notes.example/account/sign-out"
        );
        assert_eq!(
            setup()
                .signed_out_page(Some(&app_return_uri(true)))
                .unwrap(),
            "https://notes.example/account/sign-out?redirect_uri=tech.futo.notes.dev%3A%2Freturn"
        );
    }

    #[test]
    fn the_account_page_names_the_account() {
        assert_eq!(
            setup().account_page("user_2abc", None).unwrap(),
            "https://notes.example/account?sub=user_2abc"
        );
        assert_eq!(
            setup()
                .account_page("user 2&x", Some(&app_return_uri(false)))
                .unwrap(),
            "https://notes.example/account?sub=user+2%26x&redirect_uri=tech.futo.notes%3A%2Freturn"
        );
    }

    #[test]
    fn a_page_returns_only_where_a_sign_in_may() {
        for refused in ["https://evil.example/", "com.example.other:/return"] {
            assert!(setup().signed_out_page(Some(refused)).is_err(), "{refused}");
            assert!(
                setup().account_page("sub", Some(refused)).is_err(),
                "{refused}"
            );
        }
        assert!(setup()
            .signed_out_page(Some("http://127.0.0.1:49152/return"))
            .is_ok());
    }
}
