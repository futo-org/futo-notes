//! Hosted setup wire shapes: every outcome is a tagged union, never a bare string.

use serde::Serialize;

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostedSessionOutput {
    pub(crate) user_id: String,
    pub(crate) email: String,
    pub(crate) name: String,
    pub(crate) token: String,
}

impl From<futo_notes_sync::HostedSession> for HostedSessionOutput {
    fn from(session: futo_notes_sync::HostedSession) -> Self {
        Self {
            user_id: session.user_id,
            email: session.email,
            name: session.name,
            token: session.token,
        }
    }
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

/// One signed-in device. Show `deviceName`, or `userAgent` when it is null.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceSessionOutput {
    pub(crate) id: String,
    pub(crate) created_at: String,
    pub(crate) last_used_at: String,
    pub(crate) expires_at: String,
    pub(crate) user_agent: String,
    pub(crate) device_name: Option<String>,
    pub(crate) current: bool,
}

impl From<futo_notes_sync::DeviceSession> for DeviceSessionOutput {
    fn from(session: futo_notes_sync::DeviceSession) -> Self {
        Self {
            id: session.id,
            created_at: session.created_at,
            last_used_at: session.last_used_at,
            expires_at: session.expires_at,
            user_agent: session.user_agent,
            device_name: session.device_name,
            current: session.current,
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
}

impl From<futo_notes_sync::BillingStatus> for BillingStatusOutput {
    fn from(status: futo_notes_sync::BillingStatus) -> Self {
        let surface = futo_notes_sync::hosted_purchase_surface(
            futo_notes_sync::HostedDistribution::Desktop,
            None,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairingCodeOutput {
    pub(crate) payload: String,
    /// RFC 3339, five minutes from when the code was opened.
    pub(crate) expires_at: String,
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

/// Why a hosted step failed, as a variant rather than a sentence: each one is
/// a different thing for a person to do about it, and `signInAgain` in
/// particular must never be rendered as a broken vault. The sentence-carrying
/// field is `reason`, matching the name the native contract is forced into (a
/// `message` on a UniFFI error collides with `Throwable.message` in Kotlin), so
/// all three shells read one vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum HostedErrorOutput {
    /// The session is gone. Sign in again; sync state is untouched.
    SignInAgain,
    NotSignedIn,
    /// This server does not offer hosted sync.
    NotHosted {
        reason: String,
    },
    /// A redirect no sign-in on this device is waiting for. Nothing was
    /// sent; the sign-in in progress, if any, is kept.
    SignInMismatch,
    /// The provider or the API refused the sign-in. Offer it again.
    SignInRefused {
        error: String,
    },
    /// The one-time code was spent or expired. Offer the sign-in again.
    SignInExpired,
    /// The sign-in was to another account than this vault's; nothing was kept.
    SignInAccountChanged,
    /// Deleting the account needs a recent sign-in: sign in again with
    /// `reauthenticate`, then retry.
    ReauthenticationRequired,
    NoRegion,
    /// The grace period is over; the account cannot be restored.
    PurgeStarted,
    SessionNotFound,
    /// A subscription already entitles the account; nothing to buy.
    AlreadySubscribed,
    /// Manage this subscription in its app store, not the web portal.
    ManagedByStore,
    BillingUnavailable,
    /// The store subscription belongs to another FUTO account; never name it.
    StoreSubscriptionOwnedElsewhere,
    InvalidPurchase,
    /// The account is scheduled for deletion; offer restore.
    #[serde(rename_all = "camelCase")]
    AccountPendingDeletion {
        purge_at: Option<String>,
    },
    Server {
        reason: String,
    },
    Network {
        reason: String,
    },
    /// Creating a vault is an entitlement-gated write: subscribe first.
    NotEntitled,
    /// This account already has a vault. Unlock it rather than replacing it.
    VaultAlreadyExists,
    NoVault,
    VaultPasswordTooShort {
        minimum: u32,
    },
    /// The one failure a person fixes by typing again.
    WrongVaultPassword,
    /// Not a recovery key at all; caught on the device.
    RecoveryKeyFormat,
    /// A mistyped or transposed character, caught by the check character
    /// before anything is sent.
    RecoveryKeyTypo,
    WrongRecoveryKey,
    NoRecoveryKey,
    /// Another device re-wrapped this vault's key material in between. Read
    /// again and retry; nothing was overwritten and nothing is half-written.
    VaultKeyChangedElsewhere,
    /// The OS secret store refused; nothing was kept.
    SecretStore {
        reason: String,
    },
    Crypto {
        reason: String,
    },
    /// What was scanned is not a FUTO Notes pairing code. Caught on the
    /// device, with nothing sent.
    PairingCodeInvalid,
    /// The relay will not serve this pairing — unknown, expired, already
    /// collected, or another account's. The server answers all four alike, so
    /// neither does this.
    PairingRefused,
    /// A key has already been posted to this pairing. Not retryable; show a
    /// new code.
    PairingAlreadyKeyed,
    /// The pairing window closed with no key delivered.
    PairingExpired,
    /// No pairing in flight: no code being shown, and no scanned code waiting
    /// on a confirmation. A step ran out of order; nothing was sent.
    PairingNotStarted,
    /// A locked device cannot hand the vault key to another one.
    VaultLocked,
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
    Unlock,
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
            SetupStep::Unlock => Self::Unlock,
            SetupStep::Ready => Self::Ready,
        }
    }
}

impl From<futo_notes_sync::HostedError> for HostedErrorOutput {
    fn from(error: futo_notes_sync::HostedError) -> Self {
        use futo_notes_sync::HostedError;
        match error {
            HostedError::SignInAgain => Self::SignInAgain,
            HostedError::NotSignedIn => Self::NotSignedIn,
            HostedError::NotHosted(reason) => Self::NotHosted { reason },
            HostedError::Server(reason) => Self::Server { reason },
            HostedError::Network(reason) => Self::Network { reason },
            HostedError::NotEntitled => Self::NotEntitled,
            HostedError::VaultAlreadyExists => Self::VaultAlreadyExists,
            HostedError::NoVault => Self::NoVault,
            HostedError::VaultPasswordTooShort { minimum } => {
                Self::VaultPasswordTooShort { minimum }
            }
            HostedError::WrongVaultPassword => Self::WrongVaultPassword,
            HostedError::RecoveryKeyFormat => Self::RecoveryKeyFormat,
            HostedError::RecoveryKeyTypo => Self::RecoveryKeyTypo,
            HostedError::WrongRecoveryKey => Self::WrongRecoveryKey,
            HostedError::NoRecoveryKey => Self::NoRecoveryKey,
            HostedError::VaultKeyChangedElsewhere => Self::VaultKeyChangedElsewhere,
            HostedError::SecretStore(reason) => Self::SecretStore { reason },
            HostedError::Crypto(reason) => Self::Crypto { reason },
            HostedError::PairingCodeInvalid => Self::PairingCodeInvalid,
            HostedError::PairingRefused => Self::PairingRefused,
            HostedError::PairingAlreadyKeyed => Self::PairingAlreadyKeyed,
            HostedError::PairingExpired => Self::PairingExpired,
            HostedError::PairingNotStarted => Self::PairingNotStarted,
            HostedError::VaultLocked => Self::VaultLocked,
            HostedError::SignInMismatch => Self::SignInMismatch,
            HostedError::SignInRefused { error } => Self::SignInRefused { error },
            HostedError::SignInExpired => Self::SignInExpired,
            HostedError::SignInAccountChanged => Self::SignInAccountChanged,
            HostedError::ReauthenticationRequired => Self::ReauthenticationRequired,
            HostedError::NoRegion => Self::NoRegion,
            HostedError::PurgeStarted => Self::PurgeStarted,
            HostedError::SessionNotFound => Self::SessionNotFound,
            HostedError::AlreadySubscribed => Self::AlreadySubscribed,
            HostedError::ManagedByStore => Self::ManagedByStore,
            HostedError::BillingUnavailable => Self::BillingUnavailable,
            HostedError::StoreSubscriptionOwnedElsewhere => Self::StoreSubscriptionOwnedElsewhere,
            HostedError::InvalidPurchase => Self::InvalidPurchase,
            HostedError::AccountPendingDeletion { purge_at } => {
                Self::AccountPendingDeletion { purge_at }
            }
        }
    }
}
