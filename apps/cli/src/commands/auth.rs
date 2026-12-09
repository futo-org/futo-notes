//! `auth login`, `auth pair`, and `auth logout`.
//!
//! Sign-in, collection choice, key derivation, redemption, and checkpoints are
//! all the engine's. For a password the CLI records only the server and the
//! password command; for a pairing, the server in configuration and the
//! credential in its own 0600 file.

use futo_notes_sync::{PairingAccess, PairingError, SyncSession};
use serde_json::json;

use super::sync::SignIn;
use super::{sync, Context};
use crate::config::{self, Auth};
use crate::credentials;
use crate::error::{CliError, CliResult, Code};
use crate::i18n::{t, tf};
use crate::lock;
use crate::output::stdout_line;
use crate::password;
use crate::vault;

pub async fn login(ctx: &Context, server: &str, password_command: Option<&str>) -> CliResult<()> {
    // Read and changed under the configuration lock: see `lock::config_lock`.
    let _binding = lock::config_lock()?;
    let mut config = config::load()?;
    let root = vault::select_configured(&config, ctx.vault.as_deref())?;
    if !(server.starts_with("http://") || server.starts_with("https://")) {
        return Err(CliError::invalid_argument(tf(
            "cli.errors.serverUrl",
            &[("server", server)],
        )));
    }
    if let Some(current) = config.server.as_deref() {
        if config.is_paired() || !same_server(current, server) {
            return Err(CliError::invalid_argument(tf(
                "cli.errors.otherServer",
                &[("server", current)],
            )));
        }
    }
    if password_command.is_some_and(|command| password::split_command(command).is_none()) {
        return Err(CliError::invalid_argument(t(
            "cli.errors.passwordCommandParse",
        )));
    }
    let password = password::obtain(password_command, ctx.out.is_json())?;
    let vault = ctx.open_root(root)?;
    let session = SyncSession::new();
    sync::connect(&session, &vault.root, server, &password).await?;

    // Signed in: keep the configuration even if the first sync fails, so a
    // plain `sync` can retry it.
    config.server = Some(server.to_owned());
    config.password_command = password_command.map(str::to_owned);
    config::save(&config)?;
    ctx.out
        .note(&tf("cli.auth.signedIn", &[("server", server)]));

    let summary = sync::cycle(ctx, &session, &vault.root, SignIn::Password)
        .await
        .map_err(first_sync_failed)?;
    sync::report(ctx, &summary);
    Ok(())
}

/// The longest device name the server keeps.
const MAX_NAME_CHARS: usize = 100;

/// Redeems an invite link, keeps the credential, and runs the first sync.
pub async fn pair(ctx: &Context, link: &str, name: Option<&str>) -> CliResult<()> {
    // Read and changed under the configuration lock: see `lock::config_lock`.
    let _binding = lock::config_lock()?;
    let mut config = config::load()?;
    let root = vault::select_configured(&config, ctx.vault.as_deref())?;
    if let Some(current) = config.server.as_deref() {
        return Err(CliError::invalid_argument(tf(
            "cli.errors.otherServer",
            &[("server", current)],
        )));
    }
    let name = match name {
        Some(name) => name.trim().to_owned(),
        None => tf("cli.auth.defaultName", &[("host", &hostname())]),
    };
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(CliError::invalid_argument(t("cli.errors.deviceName")));
    }
    // Locked before redeeming: a busy vault must not spend the invite.
    let vault = ctx.open_root(root)?;
    let paired = futo_notes_sync::redeem_invite(link, &name)
        .await
        .map_err(pair_error)?;
    let server = paired.server_url.clone();
    let access = paired.access;
    credentials::save(&paired)?;
    config.server = Some(server.clone());
    config.password_command = None;
    config.auth = Some(Auth::Paired);
    config::save(&config)?;

    // Connected from what was just kept, exactly as every later `sync` is:
    // on hosted that includes the storage token file.
    let stored = credentials::load()?
        .ok_or_else(|| CliError::new(Code::AuthFailed, t("cli.errors.credentialsMissing")))?;
    let session = SyncSession::new();
    sync::connect_paired(&session, &vault.root, stored.into_hosted()).await?;
    let summary = sync::cycle(ctx, &session, &vault.root, SignIn::Paired)
        .await
        .map_err(first_sync_failed)?;
    sync::report_with(
        ctx,
        &summary,
        json!({"server": server, "access": access.as_str(), "name": name}),
        &tf(
            "cli.auth.paired",
            &[("server", &server), ("access", &access_label(access))],
        ),
    );
    Ok(())
}

/// `paired (read)` or `paired (read and write)`.
pub fn access_label(access: PairingAccess) -> String {
    match access {
        PairingAccess::Read => t("cli.auth.accessRead"),
        PairingAccess::Write => t("cli.auth.accessWrite"),
    }
}

fn first_sync_failed(mut error: CliError) -> CliError {
    error.message = tf("cli.errors.firstSyncFailed", &[("detail", &error.message)]);
    error
}

fn pair_error(error: PairingError) -> CliError {
    match error {
        PairingError::LinkInvalid => CliError::invalid_argument(t("cli.errors.inviteLink")),
        PairingError::InviteInvalid => {
            CliError::new(Code::InviteInvalid, t("cli.errors.inviteInvalid"))
        }
        PairingError::ServerTooOld => {
            CliError::new(Code::ServerTooOld, t("cli.errors.serverTooOld"))
        }
        PairingError::Network(detail) => sync::network_error(&detail),
        other => CliError::io(other),
    }
}

fn hostname() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer is valid for its whole length, which is passed.
    let status = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    let end = buffer.iter().position(|&byte| byte == 0).unwrap_or(0);
    if status != 0 || end == 0 {
        return "localhost".to_owned();
    }
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

pub async fn logout(ctx: &Context) -> CliResult<()> {
    // Read and changed under the configuration lock: see `lock::config_lock`.
    let _binding = lock::config_lock()?;
    let mut config = config::load()?;
    let root = vault::select_configured(&config, ctx.vault.as_deref())?;
    {
        let vault = ctx.open_root(root)?;
        let session = SyncSession::new();
        // A paired credential is connected first, so the disconnect ends its
        // session on the server (best effort) before it is forgotten.
        if config.is_paired() {
            if let Ok(Some(stored)) = credentials::load() {
                let _ = session
                    .connect_hosted(&vault.root, stored.into_hosted())
                    .await;
            }
        }
        // Keeps the ancestry records later syncs need; never deletes a note
        // here or anything on the server.
        session
            .disconnect(&vault.root)
            .await
            .map_err(|error| CliError::io(error.message()))?;
    }
    credentials::delete()?;
    config.clear_server();
    config::save(&config)?;
    ctx.out
        .success(json!({}), || stdout_line(&t("cli.auth.signedOut")));
    Ok(())
}

fn same_server(left: &str, right: &str) -> bool {
    left.trim().trim_end_matches('/') == right.trim().trim_end_matches('/')
}
