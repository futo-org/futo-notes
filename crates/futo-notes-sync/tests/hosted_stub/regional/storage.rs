//! The region's storage service: uploads that return receipts, and reads
//! single and batched, under an access token.

use serde_json::json;
use wiremock::{Request, Respond, ResponseTemplate};

use super::super::{bearer, json_response, State};
use super::hosted_error;

/// The region's storage service.
pub struct StorageRouter(pub std::sync::Arc<std::sync::Mutex<State>>);

impl Respond for StorageRouter {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().expect("stub state");
        let regional = &mut state.regional;
        let Some(user) =
            bearer(request).and_then(|token| regional.access_tokens.get(&token).cloned())
        else {
            return hosted_error(401, "invalid_token");
        };
        let path = request.url.path().to_owned();
        match (request.method.as_str(), path.as_str()) {
            ("POST", "/blobs") => {
                if request.body.is_empty() {
                    return hosted_error(400, "invalid_request");
                }
                let key = format!("{user}/{}", uuid::Uuid::now_v7());
                let size = request.body.len() as u64;
                regional.blobs.insert(key.clone(), request.body.clone());
                let receipt = format!("receipt-{}", uuid::Uuid::now_v7());
                regional
                    .receipts
                    .insert(receipt.clone(), (key.clone(), size));
                json_response(201, json!({ "key": key, "size": size, "receipt": receipt }))
            }
            ("POST", "/blobs/batch") => {
                let keys = request
                    .body_json::<serde_json::Value>()
                    .ok()
                    .and_then(|body| body["keys"].as_array().cloned())
                    .unwrap_or_default();
                let mut frames = Vec::new();
                for key in keys.iter().filter_map(serde_json::Value::as_str) {
                    frames.extend((key.len() as u16).to_be_bytes());
                    frames.extend(key.as_bytes());
                    match regional.blobs.get(key).filter(|_| key.starts_with(&user)) {
                        Some(blob) => {
                            frames.push(0);
                            frames.extend((blob.len() as u32).to_be_bytes());
                            frames.extend(blob);
                        }
                        None => {
                            frames.push(1);
                            frames.extend(0u32.to_be_bytes());
                        }
                    }
                }
                ResponseTemplate::new(200).set_body_bytes(frames)
            }
            ("GET", path) if path.starts_with("/blobs/") => {
                let key = path.trim_start_matches("/blobs/");
                match regional.blobs.get(key).filter(|_| key.starts_with(&user)) {
                    Some(blob) => ResponseTemplate::new(200).set_body_bytes(blob.clone()),
                    None => hosted_error(404, "not_found"),
                }
            }
            _ => hosted_error(404, "not_found"),
        }
    }
}
