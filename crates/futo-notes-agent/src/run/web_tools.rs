//! fetch_page's step of a run. Web search runs on OpenRouter's side, not here.
use std::sync::Arc;

use tokio::sync::watch;

use super::{cancellable, Outcome};
use crate::session::Inner;
use crate::web;

pub(super) async fn fetch_page(
    inner: &Arc<Inner>,
    cancel: &mut watch::Receiver<bool>,
    arguments: &str,
) -> Option<Outcome> {
    let done = |outcome: web::WebOutcome| Some(Outcome::Web(outcome.result, outcome.urls));
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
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
