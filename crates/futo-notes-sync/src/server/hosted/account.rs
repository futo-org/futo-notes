//! The account, its region and its devices.

use super::*;

/// How long a region may take to answer one timing request before it is
/// left out of the choice.
const ROUND_TRIP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Deserialize)]
struct RegionBody {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    endpoint: String,
}

impl From<RegionBody> for Region {
    fn from(body: RegionBody) -> Self {
        Self {
            id: body.id,
            name: body.name,
            description: body.description,
            endpoint: body.endpoint,
        }
    }
}

#[derive(Deserialize)]
struct DeletionBody {
    requested_at: String,
    purge_at: String,
}

#[derive(Deserialize)]
struct UsageBody {
    collections: u64,
    blobs: u64,
    stored_bytes: u64,
}

#[derive(Deserialize)]
pub(super) struct AccountBody {
    user: UserBody,
    /// Required by the contract; defaulted so a server from before it still
    /// reads as an account rather than failing every step that reads one.
    #[serde(default)]
    sub: String,
    region: Option<RegionBody>,
    deletion: Option<DeletionBody>,
    usage: UsageBody,
}

impl From<AccountBody> for Account {
    fn from(body: AccountBody) -> Self {
        Self {
            user_id: body.user.id,
            sub: body.sub,
            email: body.user.email,
            name: body.user.name,
            region: body.region.map(Into::into),
            deletion: body.deletion.map(|deletion| AccountDeletion {
                requested_at: deletion.requested_at,
                purge_at: deletion.purge_at,
            }),
            usage: AccountUsage {
                collections: body.usage.collections,
                blobs: body.usage.blobs,
                stored_bytes: body.usage.stored_bytes,
            },
        }
    }
}

#[derive(Deserialize)]
struct SessionBody {
    id: String,
    created_at: String,
    last_used_at: String,
    expires_at: String,
    #[serde(default)]
    user_agent: String,
    device_name: Option<String>,
    current: bool,
}

impl From<SessionBody> for DeviceSession {
    fn from(body: SessionBody) -> Self {
        Self {
            id: body.id,
            created_at: body.created_at,
            last_used_at: body.last_used_at,
            expires_at: body.expires_at,
            user_agent: body.user_agent,
            device_name: body.device_name,
            current: body.current,
        }
    }
}

impl Http {
    /// `GET /api/regions` — unauthenticated, in the server's own order.
    pub(crate) async fn regions(&self) -> Result<Vec<Region>, HostedError> {
        Ok(
            json::<Vec<RegionBody>>(self.request(Method::GET, "/api/regions"))
                .await?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    }

    /// How long one `GET /readyz` takes against this base: a region's
    /// storage service, which answers it without a token. Any answer counts,
    /// whatever its status — only the round trip is measured. `None` when
    /// nothing answers within [`ROUND_TRIP_TIMEOUT`].
    pub(crate) async fn round_trip(&self) -> Option<std::time::Duration> {
        let start = std::time::Instant::now();
        tokio::time::timeout(
            ROUND_TRIP_TIMEOUT,
            self.request(Method::GET, "/readyz").send(),
        )
        .await
        .ok()?
        .ok()?;
        Some(start.elapsed())
    }

    /// `GET /api/account`. Answers while a deletion is pending, which is why
    /// it, and not the sync contract's `GET /api/auth`, is how a saved token
    /// is checked.
    pub(crate) async fn account(&self) -> Result<Account, HostedError> {
        Ok(
            json::<AccountBody>(self.request(Method::GET, "/api/account"))
                .await?
                .into(),
        )
    }

    /// [`Http::account`] for checking a saved token: `None` is the server's
    /// own `401 invalid_session`, a session that is gone for good. Any other
    /// `401` (no code, or one an intermediary invented) stays an error, so a
    /// device does not forget a good token over a captive portal.
    pub(crate) async fn signed_in_account(&self) -> Result<Option<Account>, HostedError> {
        let response = send(self.request(Method::GET, "/api/account")).await?;
        if response.status().is_success() {
            return response
                .json::<AccountBody>()
                .await
                .map(|body| Some(body.into()))
                .map_err(|error| HostedError::Server(transport_error(error).message));
        }
        let refusal = Refusal::read(response).await;
        if refusal.is(401, "invalid_session") {
            return Ok(None);
        }
        Err(refusal.into_error())
    }

    /// `PUT /api/account/region`. `None` is the `409 region_already_chosen`:
    /// a region is fixed once chosen, so a second choice — two devices at
    /// once, or a retry after a lost answer — is not a failure, only a reason
    /// to read which region it is.
    pub(crate) async fn choose_region(
        &self,
        region_id: &str,
    ) -> Result<Option<Account>, HostedError> {
        let response = send(
            self.request(Method::PUT, "/api/account/region")
                .json(&json!({ "region_id": region_id })),
        )
        .await?;
        if response.status().is_success() {
            return response
                .json::<AccountBody>()
                .await
                .map(|body| Some(body.into()))
                .map_err(|error| HostedError::Server(transport_error(error).message));
        }
        let refusal = Refusal::read(response).await;
        if refusal.is(409, "region_already_chosen") {
            return Ok(None);
        }
        Err(refusal.into_error())
    }

    /// `DELETE /api/account` — schedules the purge. Needs a sign-in from the
    /// last ten minutes (`403 reauthentication_required` otherwise).
    pub(crate) async fn delete_account(&self) -> Result<Account, HostedError> {
        Ok(
            json::<AccountBody>(self.request(Method::DELETE, "/api/account"))
                .await?
                .into(),
        )
    }

    /// `POST /api/account/restore` — idempotent while the grace period runs.
    pub(crate) async fn restore_account(&self) -> Result<Account, HostedError> {
        Ok(
            json::<AccountBody>(self.request(Method::POST, "/api/account/restore"))
                .await?
                .into(),
        )
    }

    /// `GET /api/sessions` — every live session of this account.
    pub(crate) async fn hosted_sessions(&self) -> Result<Vec<DeviceSession>, HostedError> {
        #[derive(Deserialize)]
        struct Body {
            sessions: Vec<SessionBody>,
        }
        Ok(json::<Body>(self.request(Method::GET, "/api/sessions"))
            .await?
            .sessions
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// `DELETE /api/sessions/{id}` — signs that device out, its storage
    /// refresh token with it.
    pub(crate) async fn revoke_session(&self, id: &str) -> Result<(), HostedError> {
        let path = format!("/api/sessions/{}", urlencoding(id));
        let response = send(self.request(Method::DELETE, &path)).await?;
        if response.status().is_success() {
            return Ok(());
        }
        let refusal = Refusal::read(response).await;
        if refusal.status == 404 {
            return Err(HostedError::SessionNotFound);
        }
        Err(refusal.into_error())
    }
}
