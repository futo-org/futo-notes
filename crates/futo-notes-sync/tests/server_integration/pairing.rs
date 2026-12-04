//! Agent pairing against a live server: invites, redemption, Devices &
//! access, removal, and what a read-only session may do. Skips (saying so)
//! on a server that does not speak pairing v1, which the pinned release
//! predates.

use futo_notes_sync::{
    redeem_invite, server_info, InviteStatus, PairingAccess, PairingError, SessionKind,
    SyncErrorKind, SyncSession,
};

use super::*;

async fn pairing_server_or_skip(test: &str) -> Option<String> {
    if common::skip_if_no_server(test) {
        return None;
    }
    let server = common::server_url().unwrap();
    let info = server_info(&server).await.expect("server info");
    if info.pairing {
        Some(server)
    } else {
        eprintln!(
            "[skip] {test}: FUTO_TEST_SERVER ({}) does not speak pairing v1",
            info.version
        );
        None
    }
}

async fn app(server: &str) -> (SyncSession, PathBuf) {
    let vault = common::temp_vault();
    let session = SyncSession::new();
    session
        .connect(&vault, server, common::TEST_PASSWORD)
        .await
        .expect("app connects");
    (session, vault)
}

async fn sync(session: &SyncSession, vault: &Path) -> futo_notes_sync::SyncSummary {
    session
        .sync(vault, &no_progress, &no_pre_write)
        .await
        .expect("sync")
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_redeemed_invite_syncs_both_ways_until_removed() {
    let Some(server) =
        pairing_server_or_skip("a_redeemed_invite_syncs_both_ways_until_removed").await
    else {
        return;
    };
    let (app, app_vault) = app(&server).await;
    let invite = app.create_invite(PairingAccess::Write).await.unwrap();
    assert_eq!(
        app.invite_status(&invite.id).await.unwrap(),
        InviteStatus::Pending
    );
    assert!(app
        .access_list()
        .await
        .unwrap()
        .invites
        .iter()
        .any(|pending| pending.id == invite.id));

    let name = common::unique("integration agent");
    let paired = redeem_invite(&invite.link, &name).await.unwrap();
    assert_eq!(paired.access, PairingAccess::Write);
    assert_eq!(
        redeem_invite(&invite.link, "again").await.unwrap_err(),
        PairingError::InviteInvalid
    );
    let InviteStatus::Used {
        session: Some(agent_session),
    } = app.invite_status(&invite.id).await.unwrap()
    else {
        panic!("the invite is not used by a live session");
    };
    assert_eq!(agent_session.kind, SessionKind::Agent);
    assert_eq!(agent_session.device_name.as_deref(), Some(name.as_str()));

    let agent_vault = common::temp_vault();
    let agent = SyncSession::new();
    agent
        .connect_hosted(&agent_vault, paired.into_hosted(None))
        .await
        .unwrap();
    // An agent never reaches a full-only route.
    assert_eq!(
        agent.create_invite(PairingAccess::Read).await.unwrap_err(),
        PairingError::Forbidden
    );
    let from_agent = format!("{}.md", common::unique("from agent"));
    std::fs::write(agent_vault.join(&from_agent), "agent wrote this\n").unwrap();
    let pushed = sync(&agent, &agent_vault).await;
    assert!(pushed.failures.is_empty(), "{:?}", pushed.failure_message());
    sync(&app, &app_vault).await;
    assert_eq!(
        std::fs::read_to_string(app_vault.join(&from_agent)).unwrap(),
        "agent wrote this\n"
    );

    let list = app.access_list().await.unwrap();
    let me = list
        .sessions
        .iter()
        .find(|session| session.current)
        .unwrap();
    assert_eq!(me.kind, SessionKind::Device);
    assert_eq!(
        app.remove_access(&me.id).await.unwrap_err(),
        PairingError::Forbidden
    );
    app.remove_access(&agent_session.id).await.unwrap();
    assert!(!app
        .access_list()
        .await
        .unwrap()
        .sessions
        .iter()
        .any(|session| session.id == agent_session.id));
    assert!(matches!(
        agent.sync(&agent_vault, &no_progress, &no_pre_write).await,
        Err(SyncErrorKind::Auth(_))
    ));

    common::cleanup(&app_vault);
    common::cleanup(&agent_vault);
}

#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_cancelled_invite_cannot_be_redeemed() {
    let Some(server) = pairing_server_or_skip("a_cancelled_invite_cannot_be_redeemed").await else {
        return;
    };
    let (app, app_vault) = app(&server).await;
    let invite = app.create_invite(PairingAccess::Read).await.unwrap();
    app.cancel_invite(&invite.id).await.unwrap();
    app.cancel_invite(&invite.id).await.unwrap();
    assert_eq!(
        app.invite_status(&invite.id).await.unwrap(),
        InviteStatus::Cancelled
    );
    assert_eq!(
        redeem_invite(&invite.link, "agent").await.unwrap_err(),
        PairingError::InviteInvalid
    );
    common::cleanup(&app_vault);
}

/// A read-only session downloads, and the server refuses its uploads: the
/// note it tried to add never reaches the app.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_read_only_agent_downloads_but_cannot_upload() {
    let Some(server) =
        pairing_server_or_skip("a_read_only_agent_downloads_but_cannot_upload").await
    else {
        return;
    };
    let (app, app_vault) = app(&server).await;
    let shared = format!("{}.md", common::unique("shared"));
    std::fs::write(app_vault.join(&shared), "for the reader\n").unwrap();
    sync(&app, &app_vault).await;

    let invite = app.create_invite(PairingAccess::Read).await.unwrap();
    let paired = redeem_invite(&invite.link, "reader").await.unwrap();
    assert_eq!(paired.access, PairingAccess::Read);
    let reader_vault = common::temp_vault();
    let reader = SyncSession::new();
    reader
        .connect_hosted(&reader_vault, paired.into_hosted(None))
        .await
        .unwrap();
    sync(&reader, &reader_vault).await;
    assert_eq!(
        std::fs::read_to_string(reader_vault.join(&shared)).unwrap(),
        "for the reader\n"
    );

    let refused = format!("{}.md", common::unique("refused"));
    std::fs::write(reader_vault.join(&refused), "not allowed\n").unwrap();
    let outcome = reader
        .sync(&reader_vault, &no_progress, &no_pre_write)
        .await;
    assert!(
        outcome
            .as_ref()
            .map_or(true, |summary| !summary.failures.is_empty()),
        "a read-only upload reported success: {outcome:?}"
    );
    sync(&app, &app_vault).await;
    assert!(!app_vault.join(&refused).exists());

    common::cleanup(&app_vault);
    common::cleanup(&reader_vault);
}
