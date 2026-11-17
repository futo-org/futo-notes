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
    /// The App Store; the storefront country decides whether the web may be
    /// offered too.
    IosAppStore,
    /// GitLab releases, Obtainium, F-Droid: no store policy applies, and no
    /// Play services (ADR 0007).
    AndroidDirect,
    /// Google Play.
    AndroidPlay,
}

/// What the subscribe step may offer on this build, today, on this
/// deployment. Every `false` is a control the shell does not draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostedPurchaseSurface {
    /// Buy through StoreKit, then [`HostedSetup::submit_app_store_transaction`].
    pub app_store: bool,
    /// Buy through Play Billing, then [`HostedSetup::submit_play_purchase`].
    pub play: bool,
    /// Open [`HostedSetup::begin_checkout`]'s URL in the system browser (a
    /// Custom Tab on Android `direct`).
    pub web_checkout: bool,
    /// Name the website as plain text, with no link or button, for a web
    /// rail the build may not link to. Only Android `play` may, and only when
    /// it cannot sell through Play: Play lets a consumption-only app say where
    /// it is sold (ADR 0005, amendment), but beside its own purchase that is
    /// steering. iOS outside the US may not even say it (Guideline 3.1.1(a)).
    pub name_website: bool,
}

/// The one rule for how a build sells the subscription. No shell decides it.
///
/// - **Desktop** and **Android `direct`** link out to the web checkout: no
///   store policy applies (ADR 0005).
/// - **Android `play`** sells through Play Billing only. Play's payments
///   policy forbids leading to another way to pay, and unlike the license
///   there is now an in-app purchase to offer instead (ADR 0005, 0009). Only
///   on a deployment without Play does it name the website, in plain text.
/// - **iOS** sells through the App Store, and also links to the web checkout
///   on the US storefront only (Guideline 3.1.1(a)); an unknown storefront
///   fails closed to no link (ADR 0005). Both buttons get equal weight in the
///   US (ADR 0009, decision 4). Outside the US it does not name the website
///   either: the guideline bans the call to action, not only the link.
///
/// A rail the deployment has not configured is never offered, whatever the
/// build may sell.
pub fn hosted_purchase_surface(
    distribution: HostedDistribution,
    storefront_country: Option<&str>,
    rails: BillingRails,
) -> HostedPurchaseSurface {
    match distribution {
        HostedDistribution::Desktop | HostedDistribution::AndroidDirect => HostedPurchaseSurface {
            web_checkout: rails.web,
            ..HostedPurchaseSurface::default()
        },
        HostedDistribution::AndroidPlay => HostedPurchaseSurface {
            play: rails.play,
            name_website: rails.web && !rails.play,
            ..HostedPurchaseSurface::default()
        },
        HostedDistribution::IosAppStore => HostedPurchaseSurface {
            app_store: rails.app_store,
            web_checkout: rails.web && storefront_country == Some("USA"),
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
/// subscription is not selling one and the stores may come to treat the two
/// differently; today the answer is the same:
///
/// - **Desktop** and **Android `direct`** link out: no store policy applies.
/// - **Android `play`** names the website: Play's payments policy forbids
///   leading to another way to pay.
/// - **iOS** links out on the US storefront only; elsewhere, and on an unknown
///   storefront, it names the website (ADR 0005).
///
/// It does not read the deployment's rails: a web subscriber exists only where
/// the web rail does.
pub fn hosted_portal_surface(
    distribution: HostedDistribution,
    storefront_country: Option<&str>,
) -> HostedPortalSurface {
    match distribution {
        HostedDistribution::Desktop | HostedDistribution::AndroidDirect => {
            HostedPortalSurface::LinkOut
        }
        HostedDistribution::AndroidPlay => HostedPortalSurface::NameWebsite,
        HostedDistribution::IosAppStore if storefront_country == Some("USA") => {
            HostedPortalSurface::LinkOut
        }
        HostedDistribution::IosAppStore => HostedPortalSurface::NameWebsite,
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

    fn surface(app_store: bool, play: bool, web_checkout: bool) -> HostedPurchaseSurface {
        HostedPurchaseSurface {
            app_store,
            play,
            web_checkout,
            name_website: false,
        }
    }

    #[test]
    fn desktop_and_android_direct_link_out_to_the_web() {
        for distribution in [
            HostedDistribution::Desktop,
            HostedDistribution::AndroidDirect,
        ] {
            assert_eq!(
                hosted_purchase_surface(distribution, None, ALL),
                surface(false, false, true)
            );
        }
    }

    /// Play's payments policy: the Play build sells through Play alone,
    /// worldwide, so it takes no country.
    #[test]
    fn android_play_sells_through_play_only() {
        assert_eq!(
            hosted_purchase_surface(HostedDistribution::AndroidPlay, Some("USA"), ALL),
            surface(false, true, false)
        );
    }

    /// Where a build may not link to the web it names it only on Play, and
    /// only with no Play purchase to offer instead: iOS outside the US may not
    /// point at another way to pay at all.
    #[test]
    fn only_android_play_without_play_names_the_website() {
        for (distribution, country) in [
            (HostedDistribution::Desktop, None),
            (HostedDistribution::AndroidDirect, None),
            (HostedDistribution::AndroidPlay, None),
            (HostedDistribution::IosAppStore, Some("USA")),
            (HostedDistribution::IosAppStore, Some("DEU")),
            (HostedDistribution::IosAppStore, None),
        ] {
            assert!(
                !hosted_purchase_surface(distribution, country, ALL).name_website,
                "{distribution:?} {country:?}"
            );
        }
        let no_web = BillingRails { web: false, ..ALL };
        assert!(
            !hosted_purchase_surface(HostedDistribution::AndroidPlay, None, no_web).name_website
        );
        let no_play = BillingRails { play: false, ..ALL };
        assert!(
            hosted_purchase_surface(HostedDistribution::AndroidPlay, None, no_play).name_website
        );
    }

    #[test]
    fn ios_links_to_the_web_on_the_us_storefront_only() {
        assert_eq!(
            hosted_purchase_surface(HostedDistribution::IosAppStore, Some("USA"), ALL),
            surface(true, false, true)
        );
        for elsewhere in [Some("DEU"), Some("JPN"), Some("usa"), None] {
            assert_eq!(
                hosted_purchase_surface(HostedDistribution::IosAppStore, elsewhere, ALL),
                surface(true, false, false),
                "{elsewhere:?}"
            );
        }
    }

    #[test]
    fn a_rail_the_deployment_lacks_is_never_offered() {
        let web_only = BillingRails {
            web: true,
            ..BillingRails::default()
        };
        assert_eq!(
            hosted_purchase_surface(HostedDistribution::IosAppStore, Some("USA"), web_only),
            surface(false, false, true)
        );
        assert_eq!(
            hosted_purchase_surface(HostedDistribution::AndroidPlay, None, web_only),
            HostedPurchaseSurface {
                name_website: true,
                ..surface(false, false, false)
            }
        );
        assert_eq!(
            hosted_purchase_surface(HostedDistribution::Desktop, None, BillingRails::default()),
            surface(false, false, false)
        );
    }

    #[test]
    fn the_portal_is_linked_wherever_web_checkout_may_be() {
        use HostedPortalSurface::{LinkOut, NameWebsite};
        assert_eq!(
            hosted_portal_surface(HostedDistribution::Desktop, None),
            LinkOut
        );
        assert_eq!(
            hosted_portal_surface(HostedDistribution::AndroidDirect, None),
            LinkOut
        );
        assert_eq!(
            hosted_portal_surface(HostedDistribution::AndroidPlay, Some("USA")),
            NameWebsite
        );
        assert_eq!(
            hosted_portal_surface(HostedDistribution::IosAppStore, Some("USA")),
            LinkOut
        );
        for elsewhere in [Some("DEU"), Some("JPN"), Some("usa"), None] {
            assert_eq!(
                hosted_portal_surface(HostedDistribution::IosAppStore, elsewhere),
                NameWebsite,
                "{elsewhere:?}"
            );
        }
        // Today the two rules agree wherever the web rail exists.
        for (distribution, country) in [
            (HostedDistribution::Desktop, None),
            (HostedDistribution::AndroidDirect, None),
            (HostedDistribution::AndroidPlay, Some("USA")),
            (HostedDistribution::IosAppStore, Some("USA")),
            (HostedDistribution::IosAppStore, Some("FRA")),
        ] {
            assert_eq!(
                hosted_portal_surface(distribution, country) == LinkOut,
                hosted_purchase_surface(distribution, country, ALL).web_checkout,
                "{distribution:?} {country:?}"
            );
        }
    }
}
