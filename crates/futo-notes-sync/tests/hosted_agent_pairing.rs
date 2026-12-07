//! Agent pairing on the hosted service, against the real hosted test stack
//! (the `api`, `storage` and `mock-oidc` binaries a futo-notes-server build
//! ships). The self-hosted counterpart is `apps/cli/tests/pairing.rs`.
//!
//! The person's device is a signed-in hosted account with a vault; the agent
//! is the engine path the CLI takes (`redeem_invite`, then `connect_hosted`
//! over a store holding the storage refresh token). Only what the server
//! promises is asserted (futo-notes-server `internal/hosted/api/agents_test.go`
//! and `e2e/hosted/agent_test.go`): a read agent cannot write, an agent cannot
//! reach the account, and removing an agent ends its session and its storage
//! refresh token.
//!
//! Gated on `HOSTED_STACK_API_URL`, like `hosted_stack.rs`:
//!
//!   FUTO_NOTES_HOSTED_STACK_DIST=<server dist>/hosted just test-sync-integration

#[allow(dead_code, unused_imports)]
#[path = "hosted_scenarios/mod.rs"]
mod hosted_scenarios;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use futo_notes_sync::{
    redeem_invite, InviteStatus, PairedCredentials, PairingAccess, PairingError, RevokeOutcome,
    SessionAccess, SessionKind, SyncSession, VaultSecrets,
};

use hosted_scenarios::{Connected, DeviceSecrets};

fn stack_or_skip(test: &str) -> Option<String> {
    match std::env::var("HOSTED_STACK_API_URL") {
        Ok(api) if !api.trim().is_empty() => Some(api.trim().trim_end_matches('/').to_owned()),
        _ => {
            eprintln!("[skip] {test}: set HOSTED_STACK_API_URL (hosted-stack.sh up prints it)");
            None
        }
    }
}

macro_rules! against_the_stack {
    ($($name:ident,)+) => {
        $(
            #[tokio::test]
            #[ignore = "requires the hosted test stack (HOSTED_STACK_API_URL)"]
            async fn $name() {
                let Some(api) = stack_or_skip(stringify!($name)) else {
                    return;
                };
                let sub = format!("{}-{}", stringify!($name), uuid::Uuid::now_v7());
                hosted_scenarios::ACCOUNT.scope(sub, scenarios::$name(&api)).await;
            }
        )+
    };
}

against_the_stack! {
    a_write_agent_syncs_both_ways_until_its_access_is_removed,
    a_read_agent_reads_and_cannot_write,
}

/// The person's device: signed in, subscribed, with a vault, connected.
///
/// The one place this file makes a vault. It goes through the scenarios'
/// own `first_device`, so whatever that helper needs to make one (creating
/// the vault and confirming its recovery key) is its concern, not this file's.
async fn owner_with_a_vault(base: &str) -> Connected {
    hosted_scenarios::first_device(base).await
}

/// An agent that redeemed an invite: its own session, scratch folder and
/// secret store, the last holding the storage refresh token it was handed.
struct Agent {
    sync: SyncSession,
    store: Arc<DeviceSecrets>,
    root: PathBuf,
}

impl Agent {
    /// Keeps the storage refresh token, then connects, as the CLI does.
    async fn connect(paired: PairedCredentials) -> Self {
        let store = Arc::new(DeviceSecrets::default());
        let refresh = paired
            .storage_refresh_token
            .clone()
            .expect("a hosted redeem hands the agent a storage refresh token");
        store
            .set_storage_refresh_token(&refresh)
            .expect("keep the storage token");
        let root = scratch_folder();
        let sync = SyncSession::new();
        sync.connect_hosted(
            &root,
            paired.into_hosted(Some(Arc::clone(&store) as Arc<dyn VaultSecrets>)),
        )
        .await
        .expect("connect the agent");
        Self { sync, store, root }
    }

    async fn sync(&self) -> Result<futo_notes_sync::SyncSummary, futo_notes_sync::SyncErrorKind> {
        self.sync.sync(&self.root, &|_| {}, &|_| {}).await
    }

    fn write(&self, name: &str, content: &str) {
        std::fs::write(self.root.join(name), content).expect("write a note");
    }

    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(name)).ok()
    }

    fn storage_refresh_token(&self) -> String {
        self.store
            .storage_refresh_token()
            .expect("read the store")
            .expect("the agent still holds a storage token")
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn scratch_folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "futo-hosted-agent-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("create the agent's folder");
    root
}

/// Creates an invite on the owner's device and redeems it as `name`.
async fn pair(owner: &Connected, access: PairingAccess, name: &str) -> (String, PairedCredentials) {
    let invite = owner
        .sync
        .create_invite(access)
        .await
        .expect("create an invite on hosted");
    assert_eq!(invite.access, access);
    let paired = redeem_invite(&invite.link, name)
        .await
        .expect("redeem the invite");
    (invite.id, paired)
}

/// What the storage service says to a storage refresh token: the HTTP status
/// of `POST /api/storage/token`, the exchange every sync begins with.
async fn exchange_status(base: &str, refresh_token: &str) -> u16 {
    hosted_scenarios::test_http()
        .post(format!("{base}/api/storage/token"))
        .json(&serde_json::json!({ "refresh_token": refresh_token }))
        .send()
        .await
        .expect("reach the API")
        .status()
        .as_u16()
}

mod scenarios {
    use super::*;

    /// A write agent gets the vault key and a storage token, reads what the
    /// person wrote, writes a note the person then reads, shows in Devices &
    /// access, cannot reach the account, and once removed can neither sync
    /// nor buy storage access with its token.
    pub async fn a_write_agent_syncs_both_ways_until_its_access_is_removed(base: &str) {
        let owner = owner_with_a_vault(base).await;
        owner.write("from the person.md", "written in the app");
        owner.sync().await.expect("the person's first sync");

        let (invite_id, paired) = pair(&owner, PairingAccess::Write, "hosted write agent").await;
        assert!(
            paired.regional(),
            "the hosted service keeps blobs in a region"
        );
        assert_eq!(paired.access, PairingAccess::Write);
        assert_eq!(
            Some(paired.vault_key),
            owner.secrets.vault_key().expect("read the owner's store"),
            "the invite carried the vault's own key"
        );

        let agent = Agent::connect(paired).await;
        agent.sync().await.expect("the agent's first sync");
        assert_eq!(
            agent.read("from the person.md").as_deref(),
            Some("written in the app"),
            "the agent reads the person's note through the region"
        );

        agent.write("from the agent.md", "written by the agent");
        let pushed = agent.sync().await.expect("the agent's sync");
        assert!(
            pushed.failures.is_empty(),
            "failures: {:?}",
            pushed.failures
        );
        owner.sync().await.expect("the person's sync");
        assert_eq!(
            owner.read("from the agent.md").as_deref(),
            Some("written by the agent"),
            "the person reads the agent's note"
        );

        // The invite is spent, and the session it made is the agent's.
        let InviteStatus::Used {
            session: Some(used),
        } = owner
            .sync
            .invite_status(&invite_id)
            .await
            .expect("invite status")
        else {
            panic!("the invite is not used with a session");
        };
        assert_eq!(used.kind, SessionKind::Agent);

        // Devices & access lists it beside this device, removable.
        let access = owner.sync.access_list().await.expect("Devices & access");
        assert!(access.pairing);
        let row = access
            .sessions
            .iter()
            .find(|session| session.id == used.id)
            .expect("the agent is in Devices & access");
        assert_eq!(row.kind, SessionKind::Agent);
        assert_eq!(row.access, SessionAccess::Write);
        assert_eq!(row.device_name.as_deref(), Some("hosted write agent"));
        assert!(row.removable && !row.current);
        assert!(
            access
                .sessions
                .iter()
                .any(|session| session.current && session.kind == SessionKind::Device),
            "this device is listed and marked"
        );

        // An agent syncs and nothing more: the account's pairing surface is
        // not its to use.
        assert_eq!(
            agent.sync.access_list().await.unwrap_err(),
            PairingError::Forbidden
        );
        assert_eq!(
            agent
                .sync
                .create_invite(PairingAccess::Write)
                .await
                .unwrap_err(),
            PairingError::Forbidden
        );

        // Removing it from Devices & access, the way the hosted apps do.
        let held = agent.storage_refresh_token();
        assert_eq!(
            owner
                .setup
                .revoke_session(&owner.sync, &owner.root, &used.id)
                .await
                .expect("remove the agent"),
            RevokeOutcome::Revoked
        );
        agent.write("after removal.md", "never arrives");
        assert!(
            agent.sync().await.is_err(),
            "a removed agent's sync is refused"
        );
        assert_eq!(
            exchange_status(base, &held).await,
            401,
            "a removed agent's storage refresh token buys nothing"
        );
        owner.sync().await.expect("the person still syncs");
        assert_eq!(owner.read("after removal.md"), None);
        assert!(
            owner
                .sync
                .access_list()
                .await
                .expect("Devices & access")
                .sessions
                .iter()
                .all(|session| session.id != used.id),
            "the removed agent is gone from the list"
        );
    }

    /// A read agent reads the vault, but nothing it writes reaches the
    /// account: the server refuses its upload and its claim.
    pub async fn a_read_agent_reads_and_cannot_write(base: &str) {
        let owner = owner_with_a_vault(base).await;
        owner.write("from the person.md", "written in the app");
        owner.sync().await.expect("the person's first sync");

        let (_, paired) = pair(&owner, PairingAccess::Read, "hosted read agent").await;
        assert_eq!(paired.access, PairingAccess::Read);
        let agent = Agent::connect(paired).await;
        agent.sync().await.expect("the read agent's first sync");
        assert_eq!(
            agent.read("from the person.md").as_deref(),
            Some("written in the app"),
            "a read agent reads the person's note"
        );

        // Refused, however the cycle words it: today it reads storage's
        // `write_not_allowed` as a lapsed subscription (the Gap in
        // docs/spec/sync/agent-pairing.md), which is not this test's promise.
        agent.write("from the read agent.md", "must not arrive");
        let refused = agent.sync().await;
        assert!(
            refused
                .as_ref()
                .map(|summary| !summary.failures.is_empty() || summary.write_refusal.is_some())
                .unwrap_or(true),
            "a read agent's write was reported as synced: {refused:?}"
        );
        owner.sync().await.expect("the person's sync");
        assert_eq!(
            owner.read("from the read agent.md"),
            None,
            "a read agent's note reached the account"
        );

        let access = owner.sync.access_list().await.expect("Devices & access");
        assert!(
            access
                .sessions
                .iter()
                .any(|session| session.kind == SessionKind::Agent
                    && session.access == SessionAccess::Read
                    && session.device_name.as_deref() == Some("hosted read agent")),
            "the read agent is listed with read access"
        );
    }
}
