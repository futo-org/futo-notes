mod client;
mod contract;
mod events;
mod hosted;
mod off_caller;
mod pairing;
#[cfg(target_os = "android")]
mod platform_trust;

pub(crate) use client::folder_owner_check;
pub use client::SyncClient;
pub use contract::{
    classify_open_note, ConnectInfo, KeepDraftReason, OpenNoteDisposition, OpenNoteFacts,
    RenamePair, SyncError, SyncFailure, SyncStatus, SyncSummary, WriteRefusal,
};
pub use events::SyncEventListener;
pub use hosted::{
    hosted_portal_surface, hosted_purchase_surface, hosted_redirect_uri, hosted_return_uri,
    hosted_server_url, hosted_subscription_product_id, probe_sign_in_flow, Account,
    AccountDeletion, AccountUsage, BillingRails, BillingSource, BillingStatus, EntitlementOutcome,
    HostedDistribution, HostedError, HostedPortalSurface, HostedPurchaseSurface, HostedSession,
    HostedSetupClient, RecoveryKeyToSave, Region, RevokeOutcome, SecretStoreError, SetupStep,
    SignInFlow, VaultSecretStore,
};

pub use pairing::{
    pairing_cli_info_url, pairing_invite_minutes, pairing_server_update_url, server_info,
    set_device_identity, AccessList, AccessSession, Invite, InviteStatus, PairingAccess,
    PairingError, PendingInvite, ServerInfo, SessionAccess, SessionKind,
};

pub(crate) use events::session_listener;
pub(crate) use off_caller::off_caller;
