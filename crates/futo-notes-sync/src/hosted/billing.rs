//! The subscription: reading it, buying it on the web or in a store, and the
//! rule for which of those a build may offer.
//!
//! One flat plan, sold on the web and through the App Store and Play. Writes
//! need it; reads never do, so a lapsed account stays readable (server launch
//! plan, Decisions and C). The app writes no billing state: the server binds
//! store purchases to the account and hears about web ones from the provider.

use super::{HostedError, HostedSetup, WaitRequest, Waited};

/// The one auto-renewable monthly subscription the stores sell: the App Store
/// product and the Play subscription share this id, and both shells read it
/// from here. Its own App Store subscription group and Play subscription,
/// apart from the license's non-consumable; Family Sharing is off. Store
/// product ids are permanent once created.
pub const HOSTED_SUBSCRIPTION_PRODUCT_ID: &str = "com.futo.notes.sync.monthly";

/// Where a subscription was bought, and so where it is managed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingSource {
    Web,
    AppStore,
    Play,
}

impl BillingSource {
    pub(crate) fn from_wire(source: &str) -> Option<Self> {
        match source {
            "web" => Some(Self::Web),
            "app_store" => Some(Self::AppStore),
            "play" => Some(Self::Play),
            _ => None,
        }
    }
}

/// The ways to pay this deployment offers: a rail is on when the server has
/// that provider configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BillingRails {
    pub web: bool,
    pub app_store: bool,
    pub play: bool,
}

/// `GET /api/billing`. `entitled` is the only field to act on — it says
/// whether writes are accepted right now. The subscription fields are `None`
/// for an account that never subscribed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingStatus {
    pub entitled: bool,
    /// `active`, `grace`, `on_hold`, `expired` or `revoked`, verbatim, for a
    /// shell to put into words.
    pub status: Option<String>,
    pub source: Option<BillingSource>,
    pub product_id: Option<String>,
    /// RFC 3339: the end of the paid period.
    pub expires_at: Option<String>,
    /// RFC 3339: the end of a store's billing grace period.
    pub grace_until: Option<String>,
    pub will_renew: bool,
    /// StoreKit's `appAccountToken` and Play's `obfuscatedAccountId`, so a
    /// store purchase names this account.
    pub store_account_token: String,
    pub rails: BillingRails,
}

/// Where a build is installed from. It decides how the subscribe step may
/// sell, the way the license crate's `Distribution` decides the License
/// card's Buy (ADR 0005); the shell reports the fact and this crate decides
/// what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedDistribution {
    Desktop,
    /// The App Store.
    IosAppStore,
    /// GitLab releases, Obtainium, F-Droid: no store policy applies, and no
    /// Play services (ADR 0007).
    AndroidDirect,
    /// Google Play.
    AndroidPlay,
}

/// What the subscribe step may offer on this build, on this deployment.
/// Every `false` is a control the shell does not draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostedPurchaseSurface {
    /// Buy through StoreKit, then [`HostedSetup::submit_app_store_transaction`].
    pub app_store: bool,
    /// Buy through Play Billing, then [`HostedSetup::submit_play_purchase`].
    pub play: bool,
    /// Open [`HostedSetup::begin_checkout`]'s URL in the system browser (a
    /// Custom Tab on Android `direct`).
    pub web_checkout: bool,
}

/// The one rule for how a build sells the subscription. No shell decides it.
///
/// - **iOS** sells through the App Store and **Android `play`** through Play
///   Billing, always and only: the in-app purchase is shown whether or not
///   this deployment has that store configured (a purchase it cannot take
///   ends in the server's billing-unavailable answer), and neither ever
///   links to, or names, the web checkout.
/// - **Desktop** and **Android `direct`** link out to the web checkout where
///   the deployment has one: they have no store, and no store policy applies
///   (ADR 0005).
pub fn hosted_purchase_surface(
    distribution: HostedDistribution,
    rails: BillingRails,
) -> HostedPurchaseSurface {
    match distribution {
        HostedDistribution::Desktop | HostedDistribution::AndroidDirect => HostedPurchaseSurface {
            web_checkout: rails.web,
            ..HostedPurchaseSurface::default()
        },
        HostedDistribution::AndroidPlay => HostedPurchaseSurface {
            play: true,
            ..HostedPurchaseSurface::default()
        },
        HostedDistribution::IosAppStore => HostedPurchaseSurface {
            app_store: true,
            ..HostedPurchaseSurface::default()
        },
    }
}

/// How Manage subscription may reach the web provider's portal, for a
/// subscription bought on the web. A store-bought one is managed in its store
/// whatever this says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedPortalSurface {
    /// A button that opens [`HostedSetup::billing_portal`]'s URL.
    LinkOut,
    /// Plain text naming the website, which a person types in themselves;
    /// no link, no button.
    NameWebsite,
}

/// The one rule for how a build may point a web subscriber at the portal.
/// Its own rule, beside [`hosted_purchase_surface`], because managing a
/// subscription is not selling one:
///
/// - **Desktop** and **Android `direct`** link out: no store policy applies.
/// - **iOS** and **Android `play`** name the website, with no link: neither
///   opens a browser for billing (ADR 0005).
///
/// It does not read the deployment's rails: a web subscriber exists only where
/// the web rail does.
pub fn hosted_portal_surface(distribution: HostedDistribution) -> HostedPortalSurface {
    match distribution {
        HostedDistribution::Desktop | HostedDistribution::AndroidDirect => {
            HostedPortalSurface::LinkOut
        }
        HostedDistribution::AndroidPlay | HostedDistribution::IosAppStore => {
            HostedPortalSurface::NameWebsite
        }
    }
}

impl HostedSetup {
    /// The account's subscription and the rails this deployment offers.
    pub async fn billing_status(&self) -> Result<BillingStatus, HostedError> {
        self.authorized().await?.billing().await
    }

    /// The web checkout, as a URL to open in a browser, then
    /// [`HostedSetup::await_entitled`]. An account that is already entitled
    /// is [`HostedError::AlreadySubscribed`]: paying twice is not something a
    /// shell can do by calling this at the wrong moment.
    pub async fn begin_checkout(&self) -> Result<String, HostedError> {
        self.authorized().await?.checkout().await
    }

    /// The web provider's self-service page, minted per press. A subscription
    /// bought in a store is [`HostedError::ManagedByStore`]: open that store's
    /// own subscription screen instead.
    pub async fn billing_portal(&self) -> Result<String, HostedError> {
        self.authorized().await?.billing_portal().await
    }

    /// Hands the server a StoreKit 2 purchase or restore: the transaction's
    /// `jwsRepresentation`. Answers with the billing it now reads, so
    /// entitlement does not wait for Apple's notification. Call StoreKit's
    /// `finish()` only after this succeeds.
    ///
    /// A subscription bought under another FUTO account is
    /// [`HostedError::StoreSubscriptionOwnedElsewhere`] and is never moved.
    pub async fn submit_app_store_transaction(
        &self,
        signed_transaction: &str,
    ) -> Result<BillingStatus, HostedError> {
        self.authorized()
            .await?
            .submit_app_store_transaction(signed_transaction)
            .await
    }

    /// Hands the server a Play purchase, which it verifies and acknowledges.
    /// Binding works as for [`HostedSetup::submit_app_store_transaction`].
    pub async fn submit_play_purchase(
        &self,
        product_id: &str,
        purchase_token: &str,
    ) -> Result<BillingStatus, HostedError> {
        self.authorized()
            .await?
            .submit_play_purchase(product_id, purchase_token)
            .await
    }

    /// Polls billing until the account may write, the app cancels, or the
    /// wait runs out. A web checkout entitles the account when the payment
    /// provider's webhook lands, which is why nothing about the checkout page
    /// itself can be trusted to say whether payment succeeded.
    pub async fn await_entitled(
        &self,
        request: WaitRequest,
    ) -> Result<EntitlementOutcome, HostedError> {
        let last = std::sync::Mutex::new(None);
        let waited = self
            .wait(request, self.entitlement_schedule, || async {
                // Per poll, not per wait: `authorized` is where the TLS trust
                // is re-checked, and a root removed during a five-minute wait
                // must end it rather than vouch for the rest of it.
                let status = self.authorized().await?.billing().await?;
                let entitled = status.entitled;
                *last.lock().expect("billing status lock") = Some(status.clone());
                Ok(entitled.then_some(status))
            })
            .await?;
        Ok(match waited {
            Waited::Got(status) => EntitlementOutcome::Entitled(status),
            Waited::Cancelled => EntitlementOutcome::Cancelled,
            Waited::GaveUp => EntitlementOutcome::GaveUp(
                last.lock()
                    .expect("billing status lock")
                    .clone()
                    .expect("a wait that gave up has read billing at least once"),
            ),
        })
    }
}

/// How waiting for the account to become entitled ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntitlementOutcome {
    /// The account may write. Carry on with the wizard.
    Entitled(BillingStatus),
    /// The app stopped waiting — the checkout was abandoned.
    Cancelled,
    /// The wait ran out with the account still not entitled. The last status
    /// read is carried so a shell can say which state it is in rather than
    /// only that nothing happened.
    GaveUp(BillingStatus),
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: BillingRails = BillingRails {
        web: true,
        app_store: true,
        play: true,
    };

    const NONE: BillingRails = BillingRails {
        web: false,
        app_store: false,
        play: false,
    };

    fn surface(app_store: bool, play: bool, web_checkout: bool) -> HostedPurchaseSurface {
        HostedPurchaseSurface {
            app_store,
            play,
            web_checkout,
        }
    }

    #[test]
    fn desktop_and_android_direct_link_out_to_the_web() {
        for distribution in [
            HostedDistribution::Desktop,
            HostedDistribution::AndroidDirect,
        ] {
            assert_eq!(
                hosted_purchase_surface(distribution, ALL),
                surface(false, false, true)
            );
            assert_eq!(
                hosted_purchase_surface(distribution, NONE),
                surface(false, false, false)
            );
        }
    }

    /// The phones sell in-app, always and only: whatever the deployment
    /// configured, there is no web checkout on iOS or the Play build.
    #[test]
    fn the_phones_always_sell_in_app_and_never_on_the_web() {
        for rails in [ALL, NONE, BillingRails { web: true, ..NONE }] {
            assert_eq!(
                hosted_purchase_surface(HostedDistribution::IosAppStore, rails),
                surface(true, false, false),
                "{rails:?}"
            );
            assert_eq!(
                hosted_purchase_surface(HostedDistribution::AndroidPlay, rails),
                surface(false, true, false),
                "{rails:?}"
            );
        }
    }

    #[test]
    fn the_portal_is_linked_only_by_builds_without_a_store() {
        use HostedPortalSurface::{LinkOut, NameWebsite};
        assert_eq!(hosted_portal_surface(HostedDistribution::Desktop), LinkOut);
        assert_eq!(
            hosted_portal_surface(HostedDistribution::AndroidDirect),
            LinkOut
        );
        assert_eq!(
            hosted_portal_surface(HostedDistribution::AndroidPlay),
            NameWebsite
        );
        assert_eq!(
            hosted_portal_surface(HostedDistribution::IosAppStore),
            NameWebsite
        );
        // The portal is linked exactly where the web checkout may be.
        for distribution in [
            HostedDistribution::Desktop,
            HostedDistribution::AndroidDirect,
            HostedDistribution::AndroidPlay,
            HostedDistribution::IosAppStore,
        ] {
            assert_eq!(
                hosted_portal_surface(distribution) == LinkOut,
                hosted_purchase_surface(distribution, ALL).web_checkout,
                "{distribution:?}"
            );
        }
    }
}
