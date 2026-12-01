//! The object routes: claims by receipt, version-guarded updates, and the
//! Mutation-Id record a retry is answered from.

use serde_json::json;
use wiremock::{Request, ResponseTemplate};

use super::super::json_response;
use super::{count_down, Regional};

/// One object row, as the API stores it.
#[derive(Clone)]
pub(super) struct Object {
    pub(super) id: String,
    pub(super) version: u64,
    pub(super) change_seq: u64,
    pub(super) deleted: bool,
    pub(super) blob_key: String,
    pub(super) size_bytes: u64,
}

impl Object {
    pub(super) fn json(&self) -> serde_json::Value {
        json!({
            "id": self.id,
            "version": self.version.to_string(),
            "change_seq": self.change_seq.to_string(),
            "deleted": self.deleted,
            "blob_key": self.blob_key,
            "size_bytes": self.size_bytes.to_string(),
            "updated_at": "2026-11-17T00:00:00.000Z",
        })
    }
}

impl Regional {
    /// The receipt checks of a claim, in the API's order: the caller has
    /// already been answered from the Mutation-Id record if it had one.
    fn redeem(&mut self, receipt: &str) -> Result<(String, u64), (u16, serde_json::Value)> {
        let refused = |code: &str| (400, json!({ "code": code, "error": "invalid receipt" }));
        let used = || {
            (
                409,
                json!({ "code": "receipt_used", "error": "receipt already used" }),
            )
        };
        if count_down(&mut self.faults.receipt_expired) {
            return Err(refused("receipt_expired"));
        }
        let Some((key, size)) = self.receipts.get(receipt).cloned() else {
            return Err(refused("receipt_invalid"));
        };
        if count_down(&mut self.faults.receipt_used) || self.ledger.contains(&key) {
            return Err(used());
        }
        self.ledger.insert(key.clone());
        Ok((key, size))
    }

    /// A create under `mid`, answered from the record when `mid` has one.
    pub(super) fn create(&mut self, mid: &str, receipt: &str) -> (u16, serde_json::Value) {
        self.claims.push(mid.to_owned());
        if let Some(recorded) = self.recorded.get(mid) {
            return recorded.clone();
        }
        let (key, size) = match self.redeem(receipt) {
            Ok(redeemed) => redeemed,
            // A definitive 409 is recorded like a success; a rejected receipt
            // records nothing, so the id stays free.
            Err((409, body)) => {
                self.recorded.insert(mid.to_owned(), (409, body.clone()));
                return (409, body);
            }
            Err(refused) => return refused,
        };
        self.collection_version += 1;
        let object = Object {
            id: uuid::Uuid::now_v7().to_string(),
            version: 1,
            change_seq: self.collection_version,
            deleted: false,
            blob_key: key,
            size_bytes: size,
        };
        let body = |replayed: bool| {
            json!({
                "object": object.json(),
                "collectionVersion": self.collection_version.to_string(),
                "replayed": replayed,
            })
        };
        self.recorded.insert(mid.to_owned(), (201, body(true)));
        let answer = body(false);
        self.objects.push(object);
        (201, answer)
    }

    /// A version-guarded update.
    pub(super) fn update(
        &mut self,
        id: &str,
        version: u64,
        receipt: &str,
    ) -> (u16, serde_json::Value) {
        let Some(current) = self.objects.iter().find(|object| object.id == id).cloned() else {
            return (404, json!({ "error": "not found" }));
        };
        if version != current.version + 1 {
            return (
                409,
                json!({
                    "error": "version conflict",
                    "currentVersion": current.version,
                    "currentBlobKey": current.blob_key,
                }),
            );
        }
        let (key, size) = match self.redeem(receipt) {
            Ok(redeemed) => redeemed,
            Err(refused) => return refused,
        };
        self.collection_version += 1;
        let change_seq = self.collection_version;
        let object = self
            .objects
            .iter_mut()
            .find(|object| object.id == id)
            .expect("found above");
        object.version = version;
        object.change_seq = change_seq;
        object.deleted = false;
        object.blob_key = key;
        object.size_bytes = size;
        (
            200,
            json!({ "object": object.json(), "collectionVersion": change_seq.to_string() }),
        )
    }

    /// `POST .../objects/batch`: each entry run as its single call would be.
    pub(super) fn claim_batch(&mut self, request: &Request) -> ResponseTemplate {
        self.batch_claims += 1;
        let Some(entries) = request
            .body_json::<serde_json::Value>()
            .ok()
            .and_then(|body| body["entries"].as_array().cloned())
            .filter(|entries| !entries.is_empty() && entries.len() <= 200)
        else {
            return json_response(400, json!({ "error": "invalid json" }));
        };
        let results: Vec<serde_json::Value> = entries
            .iter()
            .map(|entry| {
                let mid = entry["mutation_id"].as_str().unwrap_or_default();
                let receipt = entry["receipt"].as_str().unwrap_or_default();
                let (status, body) = match entry["object_id"].as_str() {
                    None => self.create(mid, receipt),
                    Some(id) => self.update(id, entry["version"].as_u64().unwrap_or(0), receipt),
                };
                json!({ "status": status, "body": body })
            })
            .collect();
        json_response(200, json!({ "results": results }))
    }

    pub(super) fn delete(&mut self, id: &str) -> ResponseTemplate {
        self.collection_version += 1;
        let change_seq = self.collection_version;
        let Some(object) = self.objects.iter_mut().find(|object| object.id == id) else {
            return json_response(404, json!({ "error": "not found" }));
        };
        object.version += 1;
        object.change_seq = change_seq;
        object.deleted = true;
        json_response(
            200,
            json!({ "object": object.json(), "collectionVersion": change_seq.to_string() }),
        )
    }
}
