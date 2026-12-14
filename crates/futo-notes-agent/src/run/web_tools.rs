//! The web tools' step of a run: web_search and fetch_page.
use std::sync::Arc;

use tokio::sync::watch;

use super::{cancellable, client, Outcome};
use crate::session::Inner;
use crate::{tools, web};

/// web_search or fetch_page. Refused when no search server is set, as the tools were not
/// offered then (a conversation from a build that had them).
pub(super) async fn web_tool(
    inner: &Arc<Inner>,
    cancel: &mut watch::Receiver<bool>,
    name: &str,
    arguments: &str,
) -> Option<Outcome> {
    let done = |outcome: web::WebOutcome| Some(Outcome::Web(outcome.result, outcome.urls));
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    let base = {
        let st = inner.lock();
        st.config
            .as_ref()
            .map(|config| config.searxng_url.trim().to_owned())
    }
    .unwrap_or_default();
    if base.is_empty() {
        return done(web::WebOutcome::error(format!("{name} is not available")));
    }
    if name == tools::WEB_SEARCH {
        let client = match client(inner) {
            Ok(client) => client,
            Err(failure) => return done(web::WebOutcome::error(failure.detail)),
        };
        let outcome = cancellable(cancel, web::search(&client, &base, &args)).await?;
        return done(outcome);
    }
    let request = web::fetch_request(&args, &inner.lock().conv.seen_urls);
    let request = match request {
        Ok(request) => request,
        Err(message) => return done(web::WebOutcome::error(message)),
    };
    let client = match web_client(inner) {
        Ok(client) => client,
        Err(message) => return done(web::WebOutcome::error(message)),
    };
    let fetch = web::fetch_page(&client, request, web::is_public);
    done(cancellable(cancel, fetch).await?)
}

fn web_client(inner: &Inner) -> Result<reqwest::Client, String> {
    if let Some(client) = inner.web_client.get() {
        return Ok(client.clone());
    }
    let client = web::fetch_client(web::is_public)?;
    let _ = inner.web_client.set(client.clone());
    Ok(client)
}
