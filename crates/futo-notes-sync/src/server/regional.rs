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
//! Batch upload and claim (server step S3) slot in beside [`Http::claim`] as a
//! framed upload returning one receipt per frame and a batch claim; until then
//! [`Http::batches_writes`] keeps the dispatcher on single objects.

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
            .send(|http| {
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
