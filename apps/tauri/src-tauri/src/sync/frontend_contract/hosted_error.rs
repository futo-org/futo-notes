//! Why a hosted step failed, on the wire: one variant per thing a person can
//! do about it.

use serde::Serialize;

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
    /// New accounts are limited to approved email domains and this sign-in
    /// would have made one; another identity is needed.
    SignUpNotAllowed,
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
            HostedError::SignUpNotAllowed => Self::SignUpNotAllowed,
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
