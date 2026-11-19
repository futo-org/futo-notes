//! `status`: what the CLI is configured to do. No network, no lock.
//! A paired vault shows its access in place of the password command.

use serde_json::json;

use super::{auth, Context};
use crate::config;
use crate::credentials;
use crate::error::CliResult;
use crate::i18n::{t, tf};
use crate::output::{display, stdout_line};

pub fn run(ctx: &Context) -> CliResult<()> {
    let config = config::load()?;
    let vault = ctx.vault.clone().or(config.vault.clone());
    let has_command = config.password_command.is_some();
    // A damaged credential file is `sync`'s error to report; status only says
    // what it can see.
    let access = if config.is_paired() {
        credentials::load()
            .ok()
            .flatten()
            .map(|stored| stored.access)
    } else {
        None
    };
    let auth = match (config.is_paired(), config.server.is_some()) {
        (true, _) => Some("paired"),
        (false, true) => Some("password"),
        (false, false) => None,
    };
    ctx.out.success(
        json!({
            "vault": vault,
            "server": config.server,
            "auth": auth,
            "access": access.map(|access| access.as_str()),
            "passwordCommand": has_command,
        }),
        || {
            let vault = vault.as_ref().map_or_else(
                || t("cli.status.noVault"),
                |path| path.display().to_string(),
            );
            let server = config
                .server
                .clone()
                .unwrap_or_else(|| t("cli.status.localOnly"));
            let command = if config.is_paired() {
                let access =
                    access.map_or_else(|| t("cli.status.credentialsMissing"), auth::access_label);
                tf("cli.status.paired", &[("access", &access)])
            } else if has_command {
                t("cli.status.passwordCommandSet")
            } else {
                t("cli.status.passwordCommandUnset")
            };
            stdout_line(&display(&tf("cli.status.vault", &[("path", &vault)])));
            stdout_line(&display(&tf("cli.status.server", &[("server", &server)])));
            stdout_line(&command);
        },
    );
    Ok(())
}
