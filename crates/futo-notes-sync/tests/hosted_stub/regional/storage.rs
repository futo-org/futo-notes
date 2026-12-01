//! The region's storage service: uploads that return receipts, and reads
//! single and batched, under an access token.

use serde_json::json;
use wiremock::{Request, Respond, ResponseTemplate};

use super::super::{bearer, hosted_error, json_response, State};

/// The region's storage service.
pub struct StorageRouter(pub std::sync::Arc<std::sync::Mutex<State>>);

impl Respond for StorageRouter {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().expect("stub state");
        let regional = &mut state.regional;
        let Some((user, writes)) = bearer(request).and_then(|token| {
            regional
                .access_tokens
                .get(&token)
                .map(|access| (access.user.clone(), access.writes))
        }) else {
            return hosted_error(401, "invalid_token");
        };
        let path = request.url.path().to_owned();
        let upload = request.method.as_str() == "POST" && path.starts_with("/blobs/batch-upload")
            || (request.method.as_str(), path.as_str()) == ("POST", "/blobs");
        if upload && !writes {
            return hosted_error(403, "write_not_allowed");
        }
        match (request.method.as_str(), path.as_str()) {
            ("POST", "/blobs") => {
                if request.body.is_empty() {
                    return hosted_error(400, "invalid_request");
                }
                let (key, size, receipt) = regional.store(&user, request.body.clone());
                json_response(201, json!({ "key": key, "size": size, "receipt": receipt }))
            }
            // `[u16 idLen][id][u32 blobLen][blob]` to the end of the body.
            ("POST", "/blobs/batch-upload") => {
                regional.batch_uploads += 1;
                let body = &request.body;
                let mut at = 0;
                let mut results = Vec::new();
                while at < body.len() {
                    let Some(id_len) = body.get(at..at + 2) else {
                        return hosted_error(400, "invalid_request");
                    };
                    let id_len = u16::from_be_bytes([id_len[0], id_len[1]]) as usize;
                    at += 2;
                    let Some(id) = body.get(at..at + id_len) else {
                        return hosted_error(400, "invalid_request");
                    };
                    let id = String::from_utf8_lossy(id).into_owned();
                    at += id_len;
                    let Some(length) = body.get(at..at + 4) else {
                        return hosted_error(400, "invalid_request");
                    };
                    let length =
                        u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
                    at += 4;
                    let Some(blob) = body.get(at..at + length) else {
                        return hosted_error(400, "invalid_request");
                    };
                    at += length;
                    let (key, size, receipt) = regional.store(&user, blob.to_vec());
                    results.push(json!({
                        "id": id,
                        "status": 201,
                        "body": { "key": key, "size": size, "receipt": receipt },
                    }));
                }
                if results.is_empty() || results.len() > 200 {
                    return hosted_error(400, "invalid_request");
                }
                json_response(200, json!({ "results": results }))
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

impl super::Regional {
    /// Keeps a blob under a fresh key and signs its receipt.
    fn store(&mut self, user: &str, blob: Vec<u8>) -> (String, u64, String) {
        let key = format!("{user}/{}", uuid::Uuid::now_v7());
        let size = blob.len() as u64;
        self.blobs.insert(key.clone(), blob);
        let receipt = format!("receipt-{}", uuid::Uuid::now_v7());
        self.receipts.insert(receipt.clone(), (key.clone(), size));
        (key, size, receipt)
    }
}
