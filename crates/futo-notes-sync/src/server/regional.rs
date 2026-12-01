//! The regional blob transport: ciphertext goes to the account's region's
//! storage service, and the hosted API is handed the **receipt** storage
//! returned, never the bytes.
//!
//! A write is two requests — upload, then claim — where self-hosted has one.
//! The claim carries the same `Mutation-Id` the self-hosted write would, so
//! everything the engine knows about replaying a lost create still holds: the
//! API answers a replayed `Mutation-Id` from its record before it looks at the
//! receipt, which is why a retry may always bring a fresh upload.
//!
//! What a receipt refusal means is split by who can act on it:
//!
//! - `receipt_invalid` / `receipt_expired`: upload again and claim again under
//!   the same `Mutation-Id`, here, once. Nothing about the mutation changed.
//! - `receipt_used`: handed up as the error it is. Moving on from it means
//!   minting a new `Mutation-Id`, and only the engine, which owns the
//!   checkpoint, may do that.
//!
//! A batch is the same two steps for up to a hundred notes at once: one framed
//! `POST <region>/blobs/batch-upload` answering a receipt per frame, then one
//! `POST /api/collections/{id}/objects/batch` claiming them, each entry under
//! its own Mutation-Id and settled exactly as the single call would be. An
//! entry whose receipt was refused as invalid or expired, or whose frame
//! storage failed to keep, goes again on its own, where the single path's one
//! fresh upload applies.

use super::*;

/// The receipt codes a fresh upload fixes.
const REUPLOAD_CODES: [&str; 2] = ["receipt_invalid", "receipt_expired"];

#[derive(Deserialize)]
struct Uploaded {
    receipt: String,
}

impl Http {
    /// `POST <region>/blobs`: stores the ciphertext and returns its receipt.
    async fn upload_blob(storage: &StorageBroker, ciphertext: &[u8]) -> Result<String, HttpError> {
        let timeout = transfer_timeout(ciphertext.len() as u64);
        let response = storage
            .send_write(|http| {
                http.request(Method::POST, "/blobs")
                    .header("content-type", "application/octet-stream")
                    .timeout(timeout)
                    .body(ciphertext.to_vec())
            })
            .await?;
        if !response.status().is_success() {
            return Err(Self::response_error(response).await);
        }
        Ok(response
            .json::<Uploaded>()
            .await
            .map_err(transport_error)?
            .receipt)
    }

    /// Uploads, then sends the claim `request` builds around the receipt.
    /// Returns the claim's response, success or not, for the caller to read;
    /// an invalid or expired receipt is replaced once with a fresh upload.
    pub(super) async fn claim<F>(
        &self,
        storage: &StorageBroker,
        ciphertext: &[u8],
        request: F,
    ) -> Result<reqwest::Response, HttpError>
    where
        F: Fn(&str) -> reqwest::RequestBuilder,
    {
        let mut reuploaded = false;
        loop {
            let receipt = Self::upload_blob(storage, ciphertext).await?;
            let response = request(&receipt).send().await.map_err(transport_error)?;
            if response.status() != StatusCode::BAD_REQUEST || reuploaded {
                return Ok(response);
            }
            let error = Self::response_error(response).await;
            if !REUPLOAD_CODES.iter().any(|code| error.has_code(code)) {
                storage.note(&error);
                return Err(error);
            }
            reuploaded = true;
        }
    }
}

impl Http {
    /// The batch form of [`Http::create_object`] and [`Http::update_object`]
    /// on a regional vault: one result per entry, in order.
    pub(super) async fn claim_batch(
        &self,
        storage: &StorageBroker,
        collection: &str,
        entries: &[BatchWriteEntry],
    ) -> Result<Vec<BatchMutation>, HttpError> {
        let uploaded = Self::upload_blobs(storage, entries).await?;
        let mut results: Vec<Option<BatchMutation>> = Vec::with_capacity(entries.len());
        let mut claims = Vec::new();
        let mut claimed = Vec::new();
        for (index, (entry, upload)) in entries.iter().zip(uploaded).enumerate() {
            match upload {
                Ok(receipt) => {
                    claims.push(claim_entry(entry, &receipt));
                    claimed.push(index);
                    results.push(None);
                }
                Err(failed) => results.push(Some(failed)),
            }
        }
        if !claims.is_empty() {
            let response = self
                .request(
                    Method::POST,
                    &format!("/api/collections/{collection}/objects/batch"),
                )
                .json(&serde_json::json!({ "entries": claims }))
                .send()
                .await
                .map_err(transport_error)?;
            if !response.status().is_success() {
                return Err(Self::response_error(response).await);
            }
            let body: ClaimResults = response.json().await.map_err(transport_error)?;
            if body.results.len() != claimed.len() {
                return Err(batch_error(format!(
                    "expected {} claim results, got {}",
                    claimed.len(),
                    body.results.len()
                )));
            }
            for (index, result) in claimed.into_iter().zip(body.results) {
                // An entry's own refusal can still be about the account (no
                // region): the broker latches it as the single call would.
                storage.note(&parse_error_body(result.status, &result.body.to_string()));
                results[index] = Some(claim_outcome(&entries[index].operation, result));
            }
        }
        Ok(results
            .into_iter()
            .map(|result| result.expect("every entry has a result"))
            .collect())
    }

    /// `POST <region>/blobs/batch-upload`: each entry's ciphertext as a frame,
    /// `[u16 idLen][id][u32 blobLen][blob]`, its id the entry's index. A frame
    /// storage refused comes back as that entry's result.
    async fn upload_blobs(
        storage: &StorageBroker,
        entries: &[BatchWriteEntry],
    ) -> Result<Vec<Result<String, BatchMutation>>, HttpError> {
        let mut body = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let id = index.to_string();
            let length = u32::try_from(entry.ciphertext.len())
                .map_err(|_| batch_error("a blob exceeds u32 framing".into()))?;
            body.extend_from_slice(&(id.len() as u16).to_be_bytes());
            body.extend_from_slice(id.as_bytes());
            body.extend_from_slice(&length.to_be_bytes());
            body.extend_from_slice(&entry.ciphertext);
        }
        let timeout = transfer_timeout(body.len() as u64);
        let response = storage
            .send_write(|http| {
                http.request(Method::POST, "/blobs/batch-upload")
                    .header("content-type", "application/octet-stream")
                    .timeout(timeout)
                    .body(body.clone())
            })
            .await?;
        if !response.status().is_success() {
            return Err(Self::response_error(response).await);
        }
        let parsed: FrameResults = response.json().await.map_err(transport_error)?;
        if parsed.results.len() != entries.len() {
            return Err(batch_error(format!(
                "expected {} upload results, got {}",
                entries.len(),
                parsed.results.len()
            )));
        }
        Ok(parsed
            .results
            .into_iter()
            .enumerate()
            .map(|(index, frame)| {
                if frame.id != index.to_string() {
                    return Err(BatchMutation::Error(format!(
                        "upload result {index} answered for frame {}",
                        frame.id
                    )));
                }
                match (
                    frame.status,
                    frame.body.get("receipt").and_then(|r| r.as_str()),
                ) {
                    (201, Some(receipt)) => Ok(receipt.to_owned()),
                    // Storing it failed: try it again, alone.
                    (500, _) => Err(BatchMutation::Single),
                    (status, _) => Err(BatchMutation::Error(format!(
                        "upload frame {index} answered {status}: {}",
                        frame.body
                    ))),
                }
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct FrameResults {
    results: Vec<FrameResult>,
}

#[derive(Deserialize)]
struct FrameResult {
    id: String,
    status: u16,
    body: serde_json::Value,
}

#[derive(Deserialize)]
struct ClaimResults {
    results: Vec<ClaimResult>,
}

#[derive(Deserialize)]
struct ClaimResult {
    status: u16,
    body: serde_json::Value,
}

/// One entry of the batch claim. An update has no Mutation-Id of its own on
/// the single path; the batch needs one per entry, so it gets a fresh one per
/// request. A retry after a lost answer then meets a version conflict, which
/// the engine settles, exactly as the single update's retry does.
fn claim_entry(entry: &BatchWriteEntry, receipt: &str) -> serde_json::Value {
    match &entry.operation {
        BatchWriteOperation::Create { mutation_id } => {
            serde_json::json!({ "mutation_id": mutation_id, "receipt": receipt })
        }
        BatchWriteOperation::Update { object_id, version } => serde_json::json!({
            "mutation_id": uuid::Uuid::now_v7().to_string(),
            "object_id": object_id,
            "version": version,
            "receipt": receipt,
        }),
    }
}

/// What one claim result means, read as the single call's answer would be.
fn claim_outcome(operation: &BatchWriteOperation, result: ClaimResult) -> BatchMutation {
    let code = result.body.get("code").and_then(serde_json::Value::as_str);
    let written = || serde_json::from_value::<WriteBody>(result.body.clone());
    match (result.status, operation) {
        (201, BatchWriteOperation::Create { .. }) => match written() {
            Ok(body) if body.object.id.is_empty() => {
                BatchMutation::Error("create returned an empty object id".into())
            }
            Ok(body) if body.replayed == Some(false) => BatchMutation::Created(body.into()),
            Ok(body) => BatchMutation::Replayed(body.into()),
            Err(error) => BatchMutation::Error(error.to_string()),
        },
        (200, BatchWriteOperation::Update { object_id, .. }) => match written() {
            Ok(body) if &body.object.id == object_id => BatchMutation::Updated(body.into()),
            Ok(body) => BatchMutation::Error(format!(
                "expected object {object_id}, got {}",
                body.object.id
            )),
            Err(error) => BatchMutation::Error(error.to_string()),
        },
        (409, _) if code == Some("receipt_used") => BatchMutation::ReceiptUsed,
        (400, _) if code.is_some_and(|code| REUPLOAD_CODES.contains(&code)) => {
            BatchMutation::Single
        }
        (409, BatchWriteOperation::Update { .. })
            if result.body.get("currentVersion").is_some() =>
        {
            match serde_json::from_value::<Conflict>(result.body) {
                Ok(conflict) => BatchMutation::Conflict(conflict),
                Err(error) => BatchMutation::Error(error.to_string()),
            }
        }
        (404, BatchWriteOperation::Update { .. }) => BatchMutation::NotFound,
        (status, _) => BatchMutation::Error(format!("claim answered {status}: {}", result.body)),
    }
}

fn batch_error(message: String) -> HttpError {
    HttpError {
        purge_at: None,
        code: None,
        status: None,
        message: format!("batch upload: {message}"),
    }
}
