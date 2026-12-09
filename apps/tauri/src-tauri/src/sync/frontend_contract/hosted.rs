//! Hosted setup wire shapes: every outcome is a tagged union, never a bare string.

use serde::{Deserialize, Serialize};

// ── Hosted sync setup ─────────────────────────────────────────────────────
//
// The engine owns the sequence (`futo_notes_sync::HostedSetup`); these are its
// wire shapes. Every outcome is a tagged union rather than a bare string, so
// the frontend branches on a `kind` the same way it does for an open-note
// disposition.

/// How the app should log in to a server, read from its capability document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum SignInFlowOutput {
    #[serde(rename_all = "camelCase")]
    Hosted {
        /// Whether this deployment sells subscriptions, and therefore whether
        /// the wizard has a subscribe step.
        sells_subscriptions: bool,
    },
    Password,
    Dev,
}

impl From<futo_notes_sync::SignInFlow> for SignInFlowOutput {
    fn from(flow: futo_notes_sync::SignInFlow) -> Self {
        use futo_notes_sync::SignInFlow;
        match flow {
            SignInFlow::Hosted {
                sells_subscriptions,
            } => Self::Hosted {
                sells_subscriptions,
            },
            SignInFlow::Password => Self::Password,
            SignInFlow::Dev => Self::Dev,
        }
    }
}

/// Who is signed in. **Never the token**: session and storage tokens stay in
/// Rust, in debug builds too (ADR 0014; plan M3), so nothing the webview runs
/// can read one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostedSessionOutput {
    pub(crate) user_id: String,
    pub(crate) email: String,
    pub(crate) name: String,
}

impl From<futo_notes_sync::HostedSession> for HostedSessionOutput {
    fn from(session: futo_notes_sync::HostedSession) -> Self {
        Self {
            user_id: session.user_id,
            email: session.email,
            name: session.name,
        }
    }
}

/// How the sign-in the browser was sent to ended, when it did not fail. A
/// failure is a [`HostedErrorOutput`] instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum SignInOutcomeOutput {
    /// The browser came back and the session is kept.
    SignedIn { session: HostedSessionOutput },
    /// The wait was left, or a newer sign-in replaced this one.
    Cancelled,
    /// The browser never came back within the API's login window.
    TimedOut,
}

/// What the browser shows when it returns to the desktop's loopback address:
/// catalog text the webview resolved, since the page is served from Rust.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReturnPageInput {
    /// The page's language, a BCP 47 tag.
    pub(crate) lang: String,
    pub(crate) title: String,
    pub(crate) body: String,
}

/// A storage region. The choice is permanent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct RegionOutput {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) endpoint: String,
}

impl From<futo_notes_sync::Region> for RegionOutput {
    fn from(region: futo_notes_sync::Region) -> Self {
        Self {
            id: region.id,
            name: region.name,
            description: region.description,
            endpoint: region.endpoint,
        }
    }
}

/// A scheduled deletion, restorable until `purgeAt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountDeletionOutput {
    pub(crate) requested_at: String,
    pub(crate) purge_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountUsageOutput {
    pub(crate) collections: u64,
    pub(crate) blobs: u64,
    pub(crate) stored_bytes: u64,
}

/// What the account card reads from `GET /api/account`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountOutput {
    pub(crate) user_id: String,
    /// The identity provider's subject, which "Manage FUTO account" names.
    pub(crate) sub: String,
    pub(crate) email: String,
    pub(crate) name: String,
    pub(crate) region: Option<RegionOutput>,
    pub(crate) deletion: Option<AccountDeletionOutput>,
    pub(crate) usage: AccountUsageOutput,
}

impl From<futo_notes_sync::Account> for AccountOutput {
    fn from(account: futo_notes_sync::Account) -> Self {
        Self {
            user_id: account.user_id,
            sub: account.sub,
            email: account.email,
            name: account.name,
            region: account.region.map(Into::into),
            deletion: account.deletion.map(|deletion| AccountDeletionOutput {
                requested_at: deletion.requested_at,
                purge_at: deletion.purge_at,
            }),
            usage: AccountUsageOutput {
                collections: account.usage.collections,
                blobs: account.usage.blobs,
                stored_bytes: account.usage.stored_bytes,
            },
        }
    }
}

/// How revoking a device ended: `signedOut` means it was this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum RevokeOutcomeOutput {
    Revoked,
    SignedOut,
}

impl From<futo_notes_sync::RevokeOutcome> for RevokeOutcomeOutput {
    fn from(outcome: futo_notes_sync::RevokeOutcome) -> Self {
        match outcome {
            futo_notes_sync::RevokeOutcome::Revoked => Self::Revoked,
            futo_notes_sync::RevokeOutcome::SignedOut => Self::SignedOut,
        }
    }
}

/// Where a subscription was bought, and so where it is managed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) enum BillingSourceOutput {
    Web,
    AppStore,
    Play,
}

impl From<futo_notes_sync::BillingSource> for BillingSourceOutput {
    fn from(source: futo_notes_sync::BillingSource) -> Self {
        match source {
            futo_notes_sync::BillingSource::Web => Self::Web,
            futo_notes_sync::BillingSource::AppStore => Self::AppStore,
            futo_notes_sync::BillingSource::Play => Self::Play,
        }
    }
}

/// The ways to pay this deployment offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct BillingRailsOutput {
    pub(crate) web: bool,
    pub(crate) app_store: bool,
    pub(crate) play: bool,
}

/// What the account card reads. `entitled` is the only field to act on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct BillingStatusOutput {
    pub(crate) entitled: bool,
    /// `active`, `grace`, `on_hold`, `expired` or `revoked`, verbatim.
    pub(crate) status: Option<String>,
    pub(crate) source: Option<BillingSourceOutput>,
    pub(crate) product_id: Option<String>,
    pub(crate) expires_at: Option<String>,
    pub(crate) grace_until: Option<String>,
    pub(crate) will_renew: bool,
    pub(crate) rails: BillingRailsOutput,
    /// What the desktop subscribe step may offer: the engine's
    /// `hosted_purchase_surface` for this build, so the frontend decides
    /// nothing about how to sell.
    pub(crate) web_checkout: bool,
    /// How Manage subscription reaches the web portal for a web subscriber:
    /// the engine's `hosted_portal_surface` for this build, beside the
    /// purchase rule and never read from it.
    pub(crate) portal: PortalSurfaceOutput,
}

/// `futo_notes_sync::HostedPortalSurface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) enum PortalSurfaceOutput {
    LinkOut,
    NameWebsite,
}

impl From<futo_notes_sync::HostedPortalSurface> for PortalSurfaceOutput {
    fn from(surface: futo_notes_sync::HostedPortalSurface) -> Self {
        match surface {
            futo_notes_sync::HostedPortalSurface::LinkOut => Self::LinkOut,
            futo_notes_sync::HostedPortalSurface::NameWebsite => Self::NameWebsite,
        }
    }
}

impl From<futo_notes_sync::BillingStatus> for BillingStatusOutput {
    fn from(status: futo_notes_sync::BillingStatus) -> Self {
        let surface = futo_notes_sync::hosted_purchase_surface(
            futo_notes_sync::HostedDistribution::Desktop,
            status.rails,
        );
        Self {
            entitled: status.entitled,
            status: status.status,
            source: status.source.map(Into::into),
            product_id: status.product_id,
            expires_at: status.expires_at,
            grace_until: status.grace_until,
            will_renew: status.will_renew,
            rails: BillingRailsOutput {
                web: status.rails.web,
                app_store: status.rails.app_store,
                play: status.rails.play,
            },
            web_checkout: surface.web_checkout,
            portal: futo_notes_sync::hosted_portal_surface(
                futo_notes_sync::HostedDistribution::Desktop,
            )
            .into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum EntitlementOutcomeOutput {
    Entitled {
        status: BillingStatusOutput,
    },
    Cancelled,
    /// The wait ran out; `status` is the last reading.
    GaveUp {
        status: BillingStatusOutput,
    },
}

impl From<futo_notes_sync::EntitlementOutcome> for EntitlementOutcomeOutput {
    fn from(outcome: futo_notes_sync::EntitlementOutcome) -> Self {
        use futo_notes_sync::EntitlementOutcome;
        match outcome {
            EntitlementOutcome::Entitled(status) => Self::Entitled {
                status: status.into(),
            },
            EntitlementOutcome::Cancelled => Self::Cancelled,
            EntitlementOutcome::GaveUp(status) => Self::GaveUp {
                status: status.into(),
            },
        }
    }
}

/// What the new device shows. `payload` is the string to draw as a QR code.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairingCodeOutput {
    pub(crate) payload: String,
    /// RFC 3339, five minutes from when the code was opened.
    pub(crate) expires_at: String,
}

/// Redacted on purpose: the payload carries the pairing code secret.
impl std::fmt::Debug for PairingCodeOutput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairingCodeOutput")
            .field("payload", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// What a scanned code says, for the confirmation sheet — and **only** that.
///
/// The pairing id and the public key stay in Rust: the frontend reads the name
/// here and calls `e2ee_hosted_confirm_pairing`, which acts on the scan Rust
/// is holding. Nothing the frontend can send reaches the relay, so a wrong
/// scan has nothing to post (parent spec user story 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScannedPairingOutput {
    pub(crate) device_name: String,
    /// `ios`, `android`, or `desktop`.
    pub(crate) platform: String,
}

impl From<&futo_notes_sync::PairingRequest> for ScannedPairingOutput {
    fn from(request: &futo_notes_sync::PairingRequest) -> Self {
        Self {
            device_name: request.device_name().to_owned(),
            platform: request.platform().to_owned(),
        }
    }
}

/// How waiting for the other device ended. An expired or refused pairing is an
/// error instead, because each is something to tell the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum PairingOutcomeOutput {
    /// The key arrived and is kept. This device is unlocked.
    Paired,
    /// The pairing screen was left. Nothing was kept.
    Cancelled,
}

impl From<futo_notes_sync::PairingOutcome> for PairingOutcomeOutput {
    fn from(outcome: futo_notes_sync::PairingOutcome) -> Self {
        use futo_notes_sync::PairingOutcome;
        match outcome {
            PairingOutcome::Paired => Self::Paired,
            PairingOutcome::Cancelled => Self::Cancelled,
        }
    }
}

/// Which screen the hosted wizard is on, derived from server facts and this
/// device's secret store — never from a stored position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum SetupStepOutput {
    SignIn,
    /// The account is scheduled for deletion; offer restore.
    #[serde(rename_all = "camelCase")]
    PendingDeletion {
        purge_at: String,
    },
    /// Choose the storage region. The choice is permanent.
    ChooseRegion,
    Subscribe,
    CreateVault,
    /// This device holds a recovery key the person has not yet confirmed
    /// saving. The key is read with `e2ee_hosted_recovery_key_to_save`, never
    /// carried in the step.
    SaveRecoveryKey,
    /// The vault exists and this device does not hold its key. A vault set up
    /// by an earlier test build may have no recovery key, so only pairing opens
    /// it here.
    #[serde(rename_all = "camelCase")]
    Unlock {
        has_recovery_key: bool,
    },
    Ready,
}

impl From<futo_notes_sync::SetupStep> for SetupStepOutput {
    fn from(step: futo_notes_sync::SetupStep) -> Self {
        use futo_notes_sync::SetupStep;
        match step {
            SetupStep::SignIn => Self::SignIn,
            SetupStep::PendingDeletion { purge_at } => Self::PendingDeletion { purge_at },
            SetupStep::ChooseRegion => Self::ChooseRegion,
            SetupStep::Subscribe => Self::Subscribe,
            SetupStep::CreateVault => Self::CreateVault,
            SetupStep::SaveRecoveryKey => Self::SaveRecoveryKey,
            SetupStep::Unlock { has_recovery_key } => Self::Unlock { has_recovery_key },
            SetupStep::Ready => Self::Ready,
        }
    }
}

/// What the recovery-key save screen shows: the key, and whether it replaced an
/// older one (issued from the account card rather than at vault creation).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecoveryKeyToSaveOutput {
    pub(crate) recovery_key: String,
    pub(crate) replaces_old: bool,
}

/// Redacts the key, like the engine's record, so no log line can carry it.
impl std::fmt::Debug for RecoveryKeyToSaveOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryKeyToSaveOutput")
            .field("recovery_key", &"<redacted>")
            .field("replaces_old", &self.replaces_old)
            .finish()
    }
}

impl From<futo_notes_sync::RecoveryKeyToSave> for RecoveryKeyToSaveOutput {
    fn from(to_save: futo_notes_sync::RecoveryKeyToSave) -> Self {
        Self {
            recovery_key: to_save.recovery_key,
            replaces_old: to_save.replaces_old,
        }
    }
}
