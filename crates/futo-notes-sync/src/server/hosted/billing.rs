//! Billing: the account's subscription, the web checkout and portal, and
//! store purchases.

use super::*;

#[derive(Deserialize)]
struct RailsBody {
    web: bool,
    app_store: bool,
    play: bool,
}

#[derive(Deserialize)]
pub(crate) struct BillingBody {
    entitled: bool,
    status: Option<String>,
    source: Option<String>,
    product_id: Option<String>,
    expires_at: Option<String>,
    grace_until: Option<String>,
    #[serde(default)]
    will_renew: bool,
    store_account_token: String,
    rails: RailsBody,
}

impl From<BillingBody> for BillingStatus {
    fn from(body: BillingBody) -> Self {
        Self {
            entitled: body.entitled,
            status: body.status,
            // A source this build does not know is no source it can manage.
            source: body.source.as_deref().and_then(BillingSource::from_wire),
            product_id: body.product_id,
            expires_at: body.expires_at,
            grace_until: body.grace_until,
            will_renew: body.will_renew,
            store_account_token: body.store_account_token,
            rails: BillingRails {
                web: body.rails.web,
                app_store: body.rails.app_store,
                play: body.rails.play,
            },
        }
    }
}

#[derive(Deserialize)]
struct UrlBody {
    url: String,
}

impl Http {
    /// `GET /api/billing`.
    pub(crate) async fn billing(&self) -> Result<BillingStatus, HostedError> {
        Ok(
            json::<BillingBody>(self.request(Method::GET, "/api/billing"))
                .await?
                .into(),
        )
    }

    /// `POST /api/billing/checkout` — the web provider's checkout page. An
    /// account any source already entitles is refused `409
    /// already_subscribed`, so paying twice is not a thing a shell can do by
    /// calling this at the wrong moment.
    pub(crate) async fn checkout(&self) -> Result<String, HostedError> {
        Ok(
            json::<UrlBody>(self.request(Method::POST, "/api/billing/checkout"))
                .await?
                .url,
        )
    }

    /// `GET /api/billing/portal` — the web provider's self-service page. A
    /// store subscription is `409 managed_by_store`: it is managed in that
    /// store's own screen.
    pub(crate) async fn billing_portal(&self) -> Result<String, HostedError> {
        Ok(
            json::<UrlBody>(self.request(Method::GET, "/api/billing/portal"))
                .await?
                .url,
        )
    }

    /// `POST /api/billing/app-store/transactions` — a StoreKit 2 purchase's
    /// `jwsRepresentation`, verified and bound to this account by the server.
    pub(crate) async fn submit_app_store_transaction(
        &self,
        signed_transaction: &str,
    ) -> Result<BillingStatus, HostedError> {
        Ok(json::<BillingBody>(
            self.request(Method::POST, "/api/billing/app-store/transactions")
                .json(&json!({ "signed_transaction": signed_transaction })),
        )
        .await?
        .into())
    }

    /// `POST /api/billing/play/purchases` — a Play purchase's product and
    /// token, verified, acknowledged and bound by the server.
    pub(crate) async fn submit_play_purchase(
        &self,
        product_id: &str,
        purchase_token: &str,
    ) -> Result<BillingStatus, HostedError> {
        Ok(json::<BillingBody>(
            self.request(Method::POST, "/api/billing/play/purchases")
                .json(&json!({ "product_id": product_id, "purchase_token": purchase_token })),
        )
        .await?
        .into())
    }
}
