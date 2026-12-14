//! Request-time routing: the model's strict zero-retention endpoints, read from
//! OpenRouter's zero-retention listing. `zdr: true` alone admits Safety Retention
//! endpoints on accounts that allow them, so the request names the strict endpoints in
//! `provider.only` and the model's Safety Retention ones in `provider.ignore`. A model
//! with no strict endpoint is never sent anything.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::models::{get_json, zdr_tags};
use super::stream::failure;
use crate::{Failure, FailureKind};

/// How long one read of the listing is trusted.
const FRESH: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Routing {
    /// Strict zero-retention, tool-capable endpoint slugs. Never empty.
    pub only: Vec<String>,
    /// The model's Safety Retention endpoint slugs.
    pub ignore: Vec<String>,
}

/// The last routing read, per base URL and model.
#[derive(Default)]
pub(crate) struct RoutingCache {
    last: Mutex<Option<(String, Instant, Routing)>>,
}

impl RoutingCache {
    pub(crate) async fn get(
        &self,
        client: &reqwest::Client,
        base_url: &str,
        model: &str,
    ) -> Result<Routing, Failure> {
        let key = format!("{base_url}\n{model}");
        if let Some((held, at, routing)) = self.last.lock().unwrap().as_ref() {
            if *held == key && at.elapsed() < FRESH {
                return Ok(routing.clone());
            }
        }
        let base = base_url.trim_end_matches('/');
        let listing = get_json(client, format!("{base}/endpoints/zdr")).await?;
        let routing = routing(&listing, model)?;
        *self.last.lock().unwrap() = Some((key, Instant::now(), routing.clone()));
        Ok(routing)
    }
}

/// The routing for `model` from a `/endpoints/zdr` listing; fails closed.
pub(crate) fn routing(listing: &serde_json::Value, model: &str) -> Result<Routing, Failure> {
    let strict = zdr_tags(listing, false)?.remove(model).unwrap_or_default();
    let retained = zdr_tags(listing, true)?.remove(model).unwrap_or_default();
    // A slug that also names a retaining endpoint (itself, or as its provider prefix)
    // could route there: leave it out.
    let only: Vec<String> = strict
        .into_iter()
        .filter(|tag| {
            !retained
                .iter()
                .any(|other| other == tag || other.starts_with(&format!("{tag}/")))
        })
        .collect();
    if only.is_empty() {
        return Err(failure(
            FailureKind::RoutingRefused,
            None,
            format!(
                "{model} has no zero-retention endpoint without Safety Retention that supports \
                 tools, so nothing was sent; choose another model"
            ),
        ));
    }
    Ok(Routing {
        only,
        ignore: retained.into_iter().collect(),
    })
}
