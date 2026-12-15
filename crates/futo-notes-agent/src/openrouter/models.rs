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
    /// /models `hugging_face_id`: where the parameter count is looked up.
    pub hugging_face_id: Option<String>,
    pub scores: ModelScores,
}

/// /models `benchmarks.artificial_analysis` indexes that matter to a notes agent. Most are
/// null today, so every one is optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelScores {
    pub intelligence: Option<f64>,
    /// Tool use.
    pub agentic: Option<f64>,
    pub multilingual: Option<f64>,
}

/// The picker's sort orders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSort {
    Intelligence,
    Agentic,
    Multilingual,
    Newest,
}

/// Highest score first (ties newest first, then id). Models with no score for `sort` follow,
/// newest first, then id. Newest is created desc, then id.
pub fn sort_models(models: &mut [ModelInfo], sort: ModelSort) {
    let score = |model: &ModelInfo| match sort {
        ModelSort::Intelligence => model.scores.intelligence,
        ModelSort::Agentic => model.scores.agentic,
        ModelSort::Multilingual => model.scores.multilingual,
        ModelSort::Newest => None,
    };
    models.sort_by(|a, b| {
        let by_score = match (score(a), score(b)) {
            (Some(x), Some(y)) => y.total_cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        by_score
            .then_with(|| b.created.cmp(&a.created))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// GET {base}/endpoints/zdr and {base}/models concurrently; filter, group, join; keep only
/// open-weight models; drop models whose expiration_date < today_iso ("YYYY-MM-DD"); sort by
/// `ModelSort::Intelligence`.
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
    list_models(&zdr?, &models?, today_iso)
}

/// The listing join behind `fetch_models`, on the two parsed bodies.
fn list_models(zdr: &Value, models: &Value, today_iso: &str) -> Result<Vec<ModelInfo>, Failure> {
    let tags = zdr_tags(zdr, false)?;
    let mut out: Vec<ModelInfo> = data_rows(models)?
        .iter()
        .filter_map(|model| model_info(model, &tags, today_iso))
        .collect();
    sort_models(&mut out, ModelSort::Intelligence);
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
    if model.get("is_open_weight").and_then(Value::as_bool) != Some(true) {
        return None;
    }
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
        hugging_face_id: model
            .get("hugging_face_id")
            .and_then(Value::as_str)
            .filter(|hf| !hf.is_empty())
            .map(str::to_owned),
        scores: scores(model),
    })
}

fn scores(model: &Value) -> ModelScores {
    let index = |key: &str| {
        model
            .pointer(&format!("/benchmarks/artificial_analysis/{key}"))
            .and_then(Value::as_f64)
    };
    ModelScores {
        intelligence: index("intelligence_index"),
        agentic: index("agentic_index"),
        multilingual: index("multilingual_index"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn zdr(ids: &[&str]) -> Value {
        let rows: Vec<Value> = ids
            .iter()
            .map(|id| {
                json!({"model_id": id, "tag": format!("{id}/tag"), "safety_retention": false,
                       "supported_parameters": ["tools"]})
            })
            .collect();
        json!({ "data": rows })
    }

    fn model(id: &str, created: i64, open: Value, aa: Value) -> Value {
        json!({"id": id, "name": id, "created": created, "context_length": 1000,
               "is_open_weight": open, "hugging_face_id": format!("org/{id}"),
               "benchmarks": {"artificial_analysis": aa}})
    }

    fn ids(models: &[ModelInfo]) -> Vec<&str> {
        models.iter().map(|model| model.id.as_str()).collect()
    }

    #[test]
    fn keeps_only_open_weight_models() {
        let models = json!({"data": [
            model("open", 1, json!(true), json!({})),
            model("closed", 2, json!(false), json!({})),
            model("unknown", 3, Value::Null, json!({})),
            {"id": "missing", "created": 4},
        ]});
        let listed = list_models(
            &zdr(&["open", "closed", "unknown", "missing"]),
            &models,
            "2026-12-13",
        )
        .unwrap();
        assert_eq!(ids(&listed), ["open"]);
        assert_eq!(listed[0].hugging_face_id.as_deref(), Some("org/open"));
    }

    #[test]
    fn reads_scores_and_tolerates_nulls_and_missing_benchmarks() {
        let models = json!({"data": [
            model("a", 1, json!(true), json!({"intelligence_index": 41, "agentic_index": null,
                                               "multilingual_index": 63.5, "legal_index": 9})),
            {"id": "b", "created": 2, "is_open_weight": true},
        ]});
        let listed = list_models(&zdr(&["a", "b"]), &models, "2026-12-13").unwrap();
        let a = listed.iter().find(|model| model.id == "a").unwrap();
        assert_eq!(
            a.scores,
            ModelScores {
                intelligence: Some(41.0),
                agentic: None,
                multilingual: Some(63.5),
            }
        );
        let b = listed.iter().find(|model| model.id == "b").unwrap();
        assert_eq!(b.scores, ModelScores::default());
        assert_eq!(b.hugging_face_id, None);
    }

    fn info(id: &str, created: i64, intelligence: Option<f64>, agentic: Option<f64>) -> ModelInfo {
        ModelInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            created,
            context_length: 0,
            prompt_usd_per_mtok: None,
            completion_usd_per_mtok: None,
            expiration_date: None,
            endpoint_tags: Vec::new(),
            hugging_face_id: None,
            scores: ModelScores {
                intelligence,
                agentic,
                multilingual: None,
            },
        }
    }

    #[test]
    fn sorts_scored_first_then_unscored_newest_first() {
        let mut models = vec![
            info("old-unscored", 1, None, None),
            info("low", 2, Some(20.0), None),
            info("new-unscored", 9, None, Some(5.0)),
            info("high", 3, Some(50.0), None),
            info("tie-old", 4, Some(30.0), None),
            info("tie-new", 5, Some(30.0), None),
        ];
        sort_models(&mut models, ModelSort::Intelligence);
        assert_eq!(
            ids(&models),
            [
                "high",
                "tie-new",
                "tie-old",
                "low",
                "new-unscored",
                "old-unscored"
            ]
        );
        sort_models(&mut models, ModelSort::Agentic);
        assert_eq!(ids(&models)[0], "new-unscored");
        assert_eq!(
            ids(&models)[1..],
            ["tie-new", "tie-old", "high", "low", "old-unscored"]
        );
        sort_models(&mut models, ModelSort::Multilingual);
        assert_eq!(
            ids(&models),
            [
                "new-unscored",
                "tie-new",
                "tie-old",
                "high",
                "low",
                "old-unscored"
            ]
        );
        sort_models(&mut models, ModelSort::Newest);
        assert_eq!(
            ids(&models),
            [
                "new-unscored",
                "tie-new",
                "tie-old",
                "high",
                "low",
                "old-unscored"
            ]
        );
    }

    #[test]
    fn listing_defaults_to_intelligence_order() {
        let models = json!({"data": [
            model("newer-unscored", 9, json!(true), json!({})),
            model("scored", 1, json!(true), json!({"intelligence_index": 10})),
        ]});
        let listed =
            list_models(&zdr(&["newer-unscored", "scored"]), &models, "2026-12-13").unwrap();
        assert_eq!(ids(&listed), ["scored", "newer-unscored"]);
    }
}
