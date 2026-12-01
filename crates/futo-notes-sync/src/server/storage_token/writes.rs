//! Uploads, which a read-only storage token cannot make: storage's
//! `403 write_not_allowed` is an account without a subscription.

use std::sync::PoisonError;

use reqwest::StatusCode;

use super::super::{Http, HttpError};
use super::{Grant, StorageBroker};

impl StorageBroker {
    /// [`StorageBroker::send`] for an upload, which a read-only token cannot
    /// make. Storage's `403 write_not_allowed` comes back as the API's own
    /// refusal of a write without a subscription, `402
    /// subscription_required`, so the cycle reports one lapsed subscription
    /// rather than a storage fault per note. Before giving that answer, the
    /// first upload of a cycle exchanges once for a new token, in case the
    /// account subscribed since this one was issued.
    pub(in crate::server) async fn send_write<F>(
        &self,
        build: F,
    ) -> Result<reqwest::Response, HttpError>
    where
        F: Fn(&Http) -> reqwest::RequestBuilder,
    {
        let mut renewed_for_write = false;
        loop {
            let grant = self.grant().await.inspect_err(|error| self.note(error))?;
            if self.known_read_only(&grant) {
                if renewed_for_write || !self.take_write_recheck() {
                    return Err(subscription_required());
                }
                renewed_for_write = true;
                self.renew(&grant)
                    .await
                    .inspect_err(|error| self.note(error))?;
                continue;
            }
            let (response, used) = self.send_granted(grant, &build).await?;
            if response.status() != StatusCode::FORBIDDEN {
                return Ok(response);
            }
            let error = Http::response_error(response).await;
            if !error.has_code("write_not_allowed") {
                return Err(error);
            }
            *self
                .read_only
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(used.access_token);
        }
    }

    /// A new cycle may exchange once more for a token that can write.
    pub(crate) fn begin_cycle(&self) {
        self.write_recheck
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn take_write_recheck(&self) -> bool {
        self.write_recheck
            .swap(false, std::sync::atomic::Ordering::SeqCst)
    }

    fn known_read_only(&self, grant: &Grant) -> bool {
        self.read_only
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
            == Some(grant.access_token.as_str())
    }
}

/// The API's refusal of a write by an account without a subscription, which
/// is what storage's `write_not_allowed` means to everything above it.
fn subscription_required() -> HttpError {
    HttpError {
        purge_at: None,
        status: Some(402),
        code: Some("subscription_required".into()),
        message: "subscription required".into(),
    }
}
