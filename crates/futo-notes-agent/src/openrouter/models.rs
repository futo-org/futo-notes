use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::stream::{failure, network_failure};
use crate::{Failure, FailureKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    /// /models `created`, unix seconds (OpenRouter listing date).
    pub created: i64,
    pub context_length: u64,
    pub prompt_usd_per_mtok: Option<f64>,
    pub completion_usd_per_mtok: Option<f64>,
    /// "YYYY-MM-DD".
    pub expiration_date: Option<String>,
    /// Non-safety-retention, tool-capable ZDR endpoint slugs.
    pub endpoint_tags: Vec<String>,
}

/// GET {base}/endpoints/zdr and {base}/models concurrently; filter, group, join; drop
/// models whose expiration_date < today_iso ("YYYY-MM-DD"); sort created desc, then id.
pub async fn fetch_models(
    client: &reqwest::Client,
    base_url: &str,
    today_iso: &str,
) -> Result<Vec<ModelInfo>, Failure> {
    let base = base_url.trim_end_matches('/');
    let (zdr, models) = tokio::join!(
        get_json(client, format!("{base}/endpoints/zdr")),
        get_json(client, format!("{base}/models")),
    );
    let tags = zdr_tags(&zdr?, false)?;
    let mut out: Vec<ModelInfo> = data_rows(&models?)?
        .iter()
        .filter_map(|model| model_info(model, &tags, today_iso))
        .collect();
    out.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}

pub(super) async fn get_json(client: &reqwest::Client, url: String) -> Result<Value, Failure> {
    let response = client
        .get(&url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|error| network_failure(&error))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| network_failure(&error))?;
    if !status.is_success() {
        let shown: String = body.chars().take(2000).collect();
        return Err(failure(
            FailureKind::Network,
            Some(status.as_u16()),
            format!("HTTP {status}: {shown}"),
        ));
    }
    serde_json::from_str(&body).map_err(|error| {
        failure(
            FailureKind::Protocol,
            None,
            format!(
                "{url}: {error}: {}",
                body.chars().take(200).collect::<String>()
            ),
        )
    })
}

fn data_rows(listing: &Value) -> Result<&Vec<Value>, Failure> {
    listing
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| failure(FailureKind::Protocol, None, "listing has no data array"))
}

/// model_id -> sorted unique endpoint tags: from tool-capable rows without Safety Retention,
/// or with `retained`, from every row that does not say it has none.
pub(super) fn zdr_tags(
    listing: &Value,
    retained: bool,
) -> Result<BTreeMap<String, BTreeSet<String>>, Failure> {
    let mut tags: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in data_rows(listing)? {
        let tools = row
            .get("supported_parameters")
            .and_then(Value::as_array)
            .is_some_and(|params| params.iter().any(|param| param.as_str() == Some("tools")));
        let strict = row.get("safety_retention").and_then(Value::as_bool) == Some(false);
        let kept = if retained { !strict } else { tools && strict };
        let Some(model_id) = row.get("model_id").and_then(Value::as_str) else {
            continue;
        };
        if kept {
            let entry = tags.entry(model_id.to_owned()).or_default();
            if let Some(tag) = row.get("tag").and_then(Value::as_str) {
                entry.insert(tag.to_owned());
            }
        }
    }
    Ok(tags)
}

fn model_info(
    model: &Value,
    tags: &BTreeMap<String, BTreeSet<String>>,
    today_iso: &str,
) -> Option<ModelInfo> {
    let id = model.get("id").and_then(Value::as_str)?;
    let endpoint_tags = tags.get(id)?;
    let expiration_date = model
        .get("expiration_date")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if expiration_date
        .as_deref()
        .is_some_and(|date| date < today_iso)
    {
        return None;
    }
    let price = |key: &str| {
        let value = model.pointer(&format!("/pricing/{key}"))?;
        let per_token = value
            .as_str()
            .and_then(|text| text.parse::<f64>().ok())
            .or_else(|| value.as_f64())?;
        (per_token >= 0.0).then_some(per_token * 1e6)
    };
    Some(ModelInfo {
        id: id.to_owned(),
        name: model
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_owned(),
        created: model.get("created").and_then(Value::as_i64).unwrap_or(0),
        context_length: model
            .get("context_length")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        prompt_usd_per_mtok: price("prompt"),
        completion_usd_per_mtok: price("completion"),
        expiration_date,
        endpoint_tags: endpoint_tags.iter().cloned().collect(),
    })
}
