# CLI — Agent pairing

Part of [cli.md](../cli.md).

- `auth pair [--name <name>] <link>` connects the configured vault with an invite link a person made in the app's Sync settings; no password is involved. → [sync/agent-pairing.md](../sync/agent-pairing.md)
- It needs a configured vault (`init`), and fails with `invalid_argument` naming `auth logout` when the vault is already connected to a server.
- The name is what the app's Devices & access list shows; default `futo-notes CLI on <hostname>`. A name that is empty after trimming or longer than 100 characters fails with `invalid_argument`.
- The link is parsed by the shared rule; anything but a FUTO Notes invite link fails with `invalid_argument` before any request. Surrounding whitespace and one layer of quotes are forgiven.
- The CLI takes the vault lock before redeeming, so a busy vault never spends an invite. `init`, `auth login`, `auth pair`, `auth logout`, and `sync` also hold one configuration lock from before they read the vault's binding until they finish, so two `auth pair` runs bind a vault once: the second sees the first's server and fails `invalid_argument` without redeeming. → `lock::config_lock`, `apps/cli/tests/pairing.rs` `two_concurrent_pairs_bind_the_vault_once`
- Redemption goes through `futo_notes_sync::redeem_invite`; the part of the link after `#` is never sent to the server. It works against a self-hosted server and the hosted service alike. → `crates/futo-notes-sync/src/pairing/redeem.rs`
- Errors: a used, cancelled, expired, or unknown invite is `invite_invalid`; a server without pairing v1 is `server_too_old`; an unreachable server is `network_error`. None of them writes configuration or a credential.
- On success it writes the credential file, records the server and `"auth": "paired"` in configuration, connects with `SyncSession::connect_hosted`, and runs a full sync. It prints the server, the access, and the sync counts (`--json`: `{server, access, name, uploaded, downloaded, …}`). If the sync fails, it exits nonzero like `auth login` and keeps the pairing so `sync` can retry.
- `sync` on a paired vault connects with the stored credential, with no password. When the server refuses the session or, on hosted, its storage token (the person removed it), it fails with `access_removed`: "This device's access to your notes was removed. Ask for a new invite to reconnect." It never retries.
- A paired vault whose credential file is gone fails `sync` with `auth_failed` and names `auth logout`.
- Under a read-only pairing, `create`, `append`, `edit`, `rename`, and `move` on the configured vault fail with `read_only` before the vault is opened. Reading, listing, searching, and `sync` work. Another directory named with `--vault` is not paired and stays writable.
- `auth logout` on a paired vault ends the session on the server (`POST /api/auth/logout`, best effort), deletes the credential file and the storage token file, and clears the configuration.
- Paired sessions are agent sessions on the server: they last 90 days after last use, so a timer-driven `sync` keeps one alive indefinitely.
- A paired credential (session token and vault key) lives in its own file, `credentials.json` beside the configuration, created with mode 0600 and written atomically: `{"schemaVersion":1, "server_url", "token", "user_id", "collection_id", "vault_key" (base64), "access": "read"|"write", "regional": bool}`. → `apps/cli/src/credentials/mod.rs`
- On the hosted service (`regional`), the storage refresh token and its region endpoint live in `storage-token.json` beside it, mode 0600. The token rotates on every exchange, and each write is made durable (temporary file, fsync, rename, directory fsync) before the engine uses the access token it came with. `auth pair` writes it before the credential. → `apps/cli/src/credentials/storage.rs`

Acceptance (CLI-15): Against a pairing-capable server, an app session creates an invite; `auth pair` connects with no password, notes sync both ways, the reused link fails `invite_invalid`, and after the app removes the agent its next `sync` fails `access_removed`. A read-only pairing downloads and refuses `create` with `read_only`. → `apps/cli/tests/pairing.rs`

> **Gap:** no automated test pairs the CLI with the hosted service yet: the regional redeem and the storage token file are covered by unit tests (`pairing/tests/redeem.rs`, `credentials/storage.rs`), and the end-to-end run waits on a hosted server build that mounts pairing.
