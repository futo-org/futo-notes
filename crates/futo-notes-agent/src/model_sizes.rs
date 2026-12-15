//! Parameter counts for the model picker, from the Hugging Face model API. OpenRouter does not
//! list them. Counts never change, so they are cached in a file the shell names.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const HUGGING_FACE_BASE_URL: &str = "https://huggingface.co";

/// Lookups in flight at once.
const CONCURRENCY: usize = 6;
/// A repo with no parameter count is asked again after this long; a count is kept forever.
const RECHECK_MISSING_SECS: i64 = 30 * 86_400;
/// A renamed repo answers with a redirect to its new name.
const MAX_REDIRECTS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSize {
    pub hugging_face_id: String,
    pub parameters: u64,
    /// `format_parameter_count(parameters)`.
    pub label: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SizeCache {
    entries: BTreeMap<String, CacheEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    /// None: the repo answered but has no safetensors count, or does not exist.
    parameters: Option<u64>,
    checked_unix: i64,
}

enum Lookup {
    Found(u64),
    Missing,
    /// Network error, rate limit or server error: not cached, asked again next time.
    Failed,
}

/// The counts already in the cache file, with no network. A missing or unreadable file is empty.
pub fn cached_model_sizes(cache_path: &Path) -> Vec<ModelSize> {
    sizes(&read_cache(cache_path), None)
}

/// Looks up every id the cache does not answer, at most `CONCURRENCY` at a time, saves what it
/// learned and returns the known counts for `hugging_face_ids`. Failures are left out, never
/// raised: a model with no count simply shows none.
pub async fn fetch_model_sizes(
    client: &reqwest::Client,
    base_url: &str,
    hugging_face_ids: &[String],
    cache_path: &Path,
    now_unix: i64,
) -> Vec<ModelSize> {
    let mut cache = read_cache(cache_path);
    let mut wanted: Vec<&String> = hugging_face_ids
        .iter()
        .filter(|id| valid_id(id))
        .filter(|id| needs_lookup(cache.entries.get(id.as_str()), now_unix))
        .collect();
    wanted.sort();
    wanted.dedup();
    let base = base_url.trim_end_matches('/').to_owned();
    let permits = Arc::new(tokio::sync::Semaphore::new(CONCURRENCY));
    let mut tasks = tokio::task::JoinSet::new();
    for id in wanted {
        let (client, base, id, permits) =
            (client.clone(), base.clone(), id.clone(), permits.clone());
        tasks.spawn(async move {
            let _permit = permits.acquire_owned().await;
            let found = lookup(&client, &base, &id).await;
            (id, found)
        });
    }
    let mut changed = false;
    while let Some(joined) = tasks.join_next().await {
        let Ok((id, found)) = joined else { continue };
        let parameters = match found {
            Lookup::Found(count) => Some(count),
            Lookup::Missing => None,
            Lookup::Failed => continue,
        };
        cache.entries.insert(
            id,
            CacheEntry {
                parameters,
                checked_unix: now_unix,
            },
        );
        changed = true;
    }
    if changed {
        write_cache(cache_path, &cache);
    }
    sizes(&cache, Some(hugging_face_ids))
}

/// "27.8B", "235B", "1.2T", "350M": one decimal under 100 of a unit, none from 100 on.
pub fn format_parameter_count(count: u64) -> String {
    let n = count as f64;
    let (value, unit) = if n >= 999.5e9 {
        (n / 1e12, "T")
    } else if n >= 999.5e6 {
        (n / 1e9, "B")
    } else if n >= 999.5e3 {
        (n / 1e6, "M")
    } else {
        (n / 1e3, "K")
    };
    let text = if value >= 99.95 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    let text = text.strip_suffix(".0").unwrap_or(&text);
    format!("{text}{unit}")
}

/// `safetensors.total` of a model API body, when it is a positive integer.
fn parameter_count(body: &Value) -> Option<u64> {
    body.pointer("/safetensors/total")
        .and_then(Value::as_u64)
        .filter(|count| *count > 0)
}

fn needs_lookup(entry: Option<&CacheEntry>, now_unix: i64) -> bool {
    match entry {
        None => true,
        Some(CacheEntry {
            parameters: Some(_),
            ..
        }) => false,
        Some(CacheEntry {
            parameters: None,
            checked_unix,
        }) => now_unix - checked_unix >= RECHECK_MISSING_SECS,
    }
}

/// `owner/name` of letters, digits, `.`, `_` and `-`, neither part only dots: safe to put in a
/// URL path as it is.
fn valid_id(id: &str) -> bool {
    let mut parts = id.split('/');
    let ok = |part: Option<&str>| {
        part.is_some_and(|part| {
            !part.chars().all(|c| c == '.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

async fn lookup(client: &reqwest::Client, base: &str, id: &str) -> Lookup {
    let mut url = format!("{base}/api/models/{id}?expand[]=safetensors");
    for _ in 0..=MAX_REDIRECTS {
        let Ok(response) = client
            .get(&url)
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(20))
            .send()
            .await
        else {
            return Lookup::Failed;
        };
        let status = response.status();
        if status.is_redirection() {
            // Only a same-host path: the client follows no redirect on its own.
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .filter(|location| location.starts_with('/') && !location.starts_with("//"));
            match location {
                Some(location) => url = format!("{base}{location}"),
                None => return Lookup::Missing,
            }
            continue;
        }
        return match status.as_u16() {
            200 => match response.json::<Value>().await {
                Ok(body) => parameter_count(&body).map_or(Lookup::Missing, Lookup::Found),
                Err(_) => Lookup::Failed,
            },
            // Private, gated without access, or gone.
            401 | 403 | 404 | 410 => Lookup::Missing,
            _ => Lookup::Failed,
        };
    }
    Lookup::Missing
}

fn sizes(cache: &SizeCache, only: Option<&[String]>) -> Vec<ModelSize> {
    cache
        .entries
        .iter()
        .filter(|(id, _)| only.is_none_or(|ids| ids.contains(id)))
        .filter_map(|(id, entry)| {
            let parameters = entry.parameters?;
            Some(ModelSize {
                hugging_face_id: id.clone(),
                parameters,
                label: format_parameter_count(parameters),
            })
        })
        .collect()
}

fn read_cache(path: &Path) -> SizeCache {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Best effort: a failed write only means the next open asks again.
fn write_cache(path: &Path, cache: &SizeCache) {
    let Ok(json) = serde_json::to_string(cache) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temp = path.with_extension("tmp");
    if std::fs::write(&temp, json).is_ok() {
        let _ = std::fs::rename(&temp, path);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn formats_parameter_counts() {
        let cases = [
            (27_781_427_952, "27.8B"),
            (8_030_261_248, "8B"),
            (235_093_634_560, "235B"),
            (1_200_000_000_000, "1.2T"),
            (1_000_000_000_000, "1T"),
            (999_600_000_000, "1T"),
            (99_960_000_000, "100B"),
            (350_000_000, "350M"),
            (1_500_000, "1.5M"),
            (999_700_000, "1B"),
            (12_000, "12K"),
        ];
        for (count, label) in cases {
            assert_eq!(format_parameter_count(count), label, "{count}");
        }
    }

    #[test]
    fn reads_safetensors_total() {
        let body =
            json!({"safetensors": {"parameters": {"BF16": 27}, "total": 27_781_427_952_u64}});
        assert_eq!(parameter_count(&body), Some(27_781_427_952));
        assert_eq!(parameter_count(&json!({"id": "a/b"})), None);
        assert_eq!(parameter_count(&json!({"safetensors": {"total": 0}})), None);
        assert_eq!(
            parameter_count(&json!({"safetensors": {"total": "27"}})),
            None
        );
        assert_eq!(parameter_count(&json!({"safetensors": null})), None);
    }

    #[test]
    fn keeps_counts_and_rechecks_missing_after_thirty_days() {
        let now = 100 * 86_400;
        let found = CacheEntry {
            parameters: Some(1),
            checked_unix: 0,
        };
        assert!(needs_lookup(None, now));
        assert!(!needs_lookup(Some(&found), now));
        let missing = |days: i64| CacheEntry {
            parameters: None,
            checked_unix: now - days * 86_400,
        };
        assert!(!needs_lookup(Some(&missing(29)), now));
        assert!(needs_lookup(Some(&missing(30)), now));
    }

    #[test]
    fn accepts_only_plain_repo_ids() {
        assert!(valid_id("Qwen/Qwen3.5-27B"));
        assert!(valid_id("meta-llama/Llama_3.1-8B"));
        for bad in [
            "", "Qwen", "a/b/c", "/b", "a/", "a/b?x=1", "a/b c", "a/%2e", "a/..", "./b",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_missing_or_corrupt_cache_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sizes.json");
        assert!(cached_model_sizes(&path).is_empty());
        std::fs::write(&path, "not json").unwrap();
        assert!(cached_model_sizes(&path).is_empty());
    }
}
