//! The records and enums a hosted setup step hands back to a shell.

use super::*;

/// Which screen the wizard is on, derived from server facts and this device's
/// secret store — never from a stored position, so quitting halfway and
/// reopening lands on the right screen.
#[derive(uniffi::Enum)]
pub enum SetupStep {
    SignIn,
    /// The account is scheduled for deletion; offer restore. `purge_at` is
    /// RFC 3339.
    PendingDeletion {
        purge_at: String,
    },
    /// Choose the storage region. The choice is permanent.
    ChooseRegion,
    Subscribe,
    /// No vault yet: one button, no fields.
    CreateVault,
    /// A recovery key to save: read it with `recovery_key_to_save`.
    SaveRecoveryKey,
    /// The vault exists and this device does not hold its key. Without a
    /// recovery key (`has_recovery_key` false) only pairing opens it.
    Unlock {
        has_recovery_key: bool,
    },
    Ready,
}

impl From<sync::SetupStep> for SetupStep {
    fn from(step: sync::SetupStep) -> Self {
        match step {
            sync::SetupStep::SignIn => Self::SignIn,
            sync::SetupStep::PendingDeletion { purge_at } => Self::PendingDeletion { purge_at },
            sync::SetupStep::ChooseRegion => Self::ChooseRegion,
            sync::SetupStep::Subscribe => Self::Subscribe,
            sync::SetupStep::CreateVault => Self::CreateVault,
            sync::SetupStep::SaveRecoveryKey => Self::SaveRecoveryKey,
            sync::SetupStep::Unlock { has_recovery_key } => Self::Unlock { has_recovery_key },
            sync::SetupStep::Ready => Self::Ready,
        }
    }
}

/// What the save screen shows. The generated Kotlin `toString` and Swift
/// `description` print `recovery_key`: a shell must never log this record.
#[derive(uniffi::Record)]
pub struct RecoveryKeyToSave {
    /// Formatted for display: 14 groups of 4, joined by dashes.
    pub recovery_key: String,
    /// It replaces a key that stopped working ("New recovery key"): show the
    /// "replaced" line.
    pub replaces_old: bool,
}

impl From<sync::RecoveryKeyToSave> for RecoveryKeyToSave {
    fn from(to_save: sync::RecoveryKeyToSave) -> Self {
        Self {
            recovery_key: to_save.recovery_key,
            replaces_old: to_save.replaces_old,
        }
    }
}

/// The redirect address a phone signs in through: the app's own scheme,
/// `tech.futo.notes` for release builds and `tech.futo.notes.dev` for dev
/// builds, so the two never claim each other's redirects.
#[uniffi::export]
pub fn hosted_redirect_uri(dev_build: bool) -> String {
    sync::app_redirect_uri(dev_build)
}

/// Where the account pages (`signed_out_page`, `account_page`) send the
/// browser back to on a phone: the same scheme as the sign-in, on a path that
/// is not a sign-in, so the shell brings the app back and completes nothing.
#[uniffi::export]
pub fn hosted_return_uri(dev_build: bool) -> String {
    sync::app_return_uri(dev_build)
}

/// How the app should log in to a server, read from its capability document.
#[derive(uniffi::Enum)]
pub enum SignInFlow {
    /// Sign in with FUTO. `sells_subscriptions` says whether the wizard has a
    /// subscribe step.
    Hosted {
        sells_subscriptions: bool,
    },
    Password,
    Dev,
}

impl From<sync::SignInFlow> for SignInFlow {
    fn from(flow: sync::SignInFlow) -> Self {
        match flow {
            sync::SignInFlow::Hosted {
                sells_subscriptions,
            } => Self::Hosted {
                sells_subscriptions,
            },
            sync::SignInFlow::Password => Self::Password,
            sync::SignInFlow::Dev => Self::Dev,
        }
    }
}

/// Reads a server's capability document and says which sign-in to offer.
#[uniffi::export(async_runtime = "tokio")]
pub async fn probe_sign_in_flow(server_url: String) -> Result<SignInFlow, HostedError> {
    off_caller(async move { Ok(sync::probe_sign_in_flow(&server_url).await?.into()) }).await
}

/// Who is signed in. Deliberately without the session token: tokens stay in
/// Rust, and a shell only ever needs to say whose account this is (ADR 0014,
/// Consequences).
#[derive(uniffi::Record)]
pub struct HostedSession {
    pub user_id: String,
    pub email: String,
    pub name: String,
}

impl From<sync::HostedSession> for HostedSession {
    fn from(session: sync::HostedSession) -> Self {
        Self {
            user_id: session.user_id,
            email: session.email,
            name: session.name,
        }
    }
}

/// A storage region. The choice is permanent.
#[derive(uniffi::Record)]
pub struct Region {
    pub id: String,
    pub name: String,
    pub description: String,
    pub endpoint: String,
}

impl From<sync::Region> for Region {
    fn from(region: sync::Region) -> Self {
        Self {
            id: region.id,
            name: region.name,
            description: region.description,
            endpoint: region.endpoint,
        }
    }
}

/// A scheduled deletion, restorable until `purge_at` (RFC 3339).
#[derive(uniffi::Record)]
pub struct AccountDeletion {
    pub requested_at: String,
    pub purge_at: String,
}

#[derive(uniffi::Record)]
pub struct AccountUsage {
    pub collections: u64,
    pub blobs: u64,
    pub stored_bytes: u64,
}

/// What the account card reads.
#[derive(uniffi::Record)]
pub struct Account {
    pub user_id: String,
    /// The identity provider's subject, for `account_page`. Empty from a
    /// server too old to send it.
    pub sub: String,
    pub email: String,
    pub name: String,
    pub region: Option<Region>,
    pub deletion: Option<AccountDeletion>,
    pub usage: AccountUsage,
}

impl From<sync::Account> for Account {
    fn from(account: sync::Account) -> Self {
        Self {
            user_id: account.user_id,
            sub: account.sub,
            email: account.email,
            name: account.name,
            region: account.region.map(Into::into),
            deletion: account.deletion.map(|deletion| AccountDeletion {
                requested_at: deletion.requested_at,
                purge_at: deletion.purge_at,
            }),
            usage: AccountUsage {
                collections: account.usage.collections,
                blobs: account.usage.blobs,
                stored_bytes: account.usage.stored_bytes,
            },
        }
    }
}

/// How revoking a device ended. `SignedOut` means it was this device, which
/// is now signed out exactly as `sign_out` would leave it.
#[derive(uniffi::Enum)]
pub enum RevokeOutcome {
    Revoked,
    SignedOut,
}

impl From<sync::RevokeOutcome> for RevokeOutcome {
    fn from(outcome: sync::RevokeOutcome) -> Self {
        match outcome {
            sync::RevokeOutcome::Revoked => Self::Revoked,
            sync::RevokeOutcome::SignedOut => Self::SignedOut,
        }
    }
}

/// Where a subscription was bought, and so where it is managed.
#[derive(uniffi::Enum)]
pub enum BillingSource {
    Web,
    AppStore,
    Play,
}

impl From<sync::BillingSource> for BillingSource {
    fn from(source: sync::BillingSource) -> Self {
        match source {
            sync::BillingSource::Web => Self::Web,
            sync::BillingSource::AppStore => Self::AppStore,
            sync::BillingSource::Play => Self::Play,
        }
    }
}

/// The ways to pay this deployment offers.
#[derive(uniffi::Record)]
pub struct BillingRails {
    pub web: bool,
    pub app_store: bool,
    pub play: bool,
}

impl From<sync::BillingRails> for BillingRails {
    fn from(rails: sync::BillingRails) -> Self {
        Self {
            web: rails.web,
            app_store: rails.app_store,
            play: rails.play,
        }
    }
}

impl From<BillingRails> for sync::BillingRails {
    fn from(rails: BillingRails) -> Self {
        Self {
            web: rails.web,
            app_store: rails.app_store,
            play: rails.play,
        }
    }
}

#[derive(uniffi::Record)]
pub struct BillingStatus {
    /// The only field to act on: may this account write right now?
    pub entitled: bool,
    /// `active`, `grace`, `on_hold`, `expired` or `revoked`, verbatim.
    pub status: Option<String>,
    pub source: Option<BillingSource>,
    pub product_id: Option<String>,
    pub expires_at: Option<String>,
    pub grace_until: Option<String>,
    pub will_renew: bool,
    /// StoreKit's `appAccountToken`, Play's `obfuscatedAccountId`.
    pub store_account_token: String,
    pub rails: BillingRails,
}

impl From<sync::BillingStatus> for BillingStatus {
    fn from(status: sync::BillingStatus) -> Self {
        Self {
            entitled: status.entitled,
            status: status.status,
            source: status.source.map(Into::into),
            product_id: status.product_id,
            expires_at: status.expires_at,
            grace_until: status.grace_until,
            will_renew: status.will_renew,
            store_account_token: status.store_account_token,
            rails: status.rails.into(),
        }
    }
}

#[derive(uniffi::Enum)]
pub enum EntitlementOutcome {
    Entitled {
        status: BillingStatus,
    },
    Cancelled,
    /// The wait ran out; `status` is the last reading.
    GaveUp {
        status: BillingStatus,
    },
}

/// Where this build is installed from — the fact the shell reports so Rust
/// can decide how the subscribe step sells.
#[derive(uniffi::Enum)]
pub enum HostedDistribution {
    Desktop,
    IosAppStore,
    AndroidDirect,
    AndroidPlay,
}

impl From<HostedDistribution> for sync::HostedDistribution {
    fn from(distribution: HostedDistribution) -> Self {
        match distribution {
            HostedDistribution::Desktop => Self::Desktop,
            HostedDistribution::IosAppStore => Self::IosAppStore,
            HostedDistribution::AndroidDirect => Self::AndroidDirect,
            HostedDistribution::AndroidPlay => Self::AndroidPlay,
        }
    }
}

/// What the subscribe step may offer. A `false` is a control not drawn.
#[derive(uniffi::Record)]
pub struct HostedPurchaseSurface {
    pub app_store: bool,
    pub play: bool,
    pub web_checkout: bool,
}

/// The one rule for how this build sells the subscription
/// (`futo_notes_sync::hosted_purchase_surface`).
#[uniffi::export]
pub fn hosted_purchase_surface(
    distribution: HostedDistribution,
    rails: BillingRails,
) -> HostedPurchaseSurface {
    let surface = sync::hosted_purchase_surface(distribution.into(), rails.into());
    HostedPurchaseSurface {
        app_store: surface.app_store,
        play: surface.play,
        web_checkout: surface.web_checkout,
    }
}

/// The store subscription both phone shells buy, restore and manage
/// (`futo_notes_sync::HOSTED_SUBSCRIPTION_PRODUCT_ID`), so neither hardcodes it.
#[uniffi::export]
pub fn hosted_subscription_product_id() -> String {
    sync::HOSTED_SUBSCRIPTION_PRODUCT_ID.to_string()
}

/// How Manage subscription reaches the web portal for a web subscriber.
#[derive(uniffi::Enum)]
pub enum HostedPortalSurface {
    /// A button that opens `billing_portal`'s URL.
    LinkOut,
    /// Plain text naming the website; no link.
    NameWebsite,
}

/// The one rule for how this build may point a web subscriber at the portal
/// (`futo_notes_sync::hosted_portal_surface`), beside
/// `hosted_purchase_surface`.
#[uniffi::export]
pub fn hosted_portal_surface(distribution: HostedDistribution) -> HostedPortalSurface {
    match sync::hosted_portal_surface(distribution.into()) {
        sync::HostedPortalSurface::LinkOut => HostedPortalSurface::LinkOut,
        sync::HostedPortalSurface::NameWebsite => HostedPortalSurface::NameWebsite,
    }
}

/// The hosted server this build signs in to: the baked address, or in a
/// debug build the `FUTO_HOSTED_SERVER` override, normalized exactly as a
/// setup normalizes it. A shell scopes its hosted secrets to it
/// (`<slot>|<server>|<root>`) and builds its setup with
/// `HostedSetupClient.at(hosted_server_url(), …)`, so a secret is only ever
/// read back by the server that issued it.
#[uniffi::export]
pub fn hosted_server_url() -> String {
    sync::hosted_server()
        .trim()
        .trim_end_matches('/')
        .to_owned()
}

/// What the new device shows: the string to draw as a QR code, and when it
/// stops being scannable.
#[derive(uniffi::Record)]
pub struct PairingCode {
    pub payload: String,
    /// RFC 3339, five minutes from when the code was opened.
    pub expires_at: String,
}

/// A scanned pairing code, parsed and nothing more.
///
/// An **opaque handle on purpose**: a shell reads the name to put on the
/// confirmation sheet and hands the same object back to `confirm_pairing`. It
/// cannot build one, which is what makes the confirmation a real gate rather
/// than a convention — a wrong scan has nothing to send.
#[derive(uniffi::Object)]
pub struct PairingRequest(pub(super) sync::PairingRequest);

#[uniffi::export]
impl PairingRequest {
    /// What the new device calls itself. Self-reported by that device and
    /// shown verbatim on the confirmation sheet.
    pub fn device_name(&self) -> String {
        self.0.device_name().to_owned()
    }

    /// `ios`, `android`, or `desktop`.
    pub fn platform(&self) -> String {
        self.0.platform().to_owned()
    }
}

/// How waiting for the other device ended. An expired or refused pairing is an
/// error, because each is something to tell the person; these two are not.
#[derive(uniffi::Enum)]
pub enum PairingOutcome {
    /// The key arrived and is kept. This device is unlocked.
    Paired,
    /// The pairing screen was left. Nothing was kept.
    Cancelled,
}
