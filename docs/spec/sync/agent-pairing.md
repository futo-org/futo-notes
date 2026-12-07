## Agent pairing

A person connected to a self-hosted server in password mode, or signed in to
the hosted service, can let one more client in — typically a coding agent
running the `futo-notes` CLI — with a one-time invite instead of the password.
Creating the invite is the approval; the app need not be open when it is
redeemed. Folder or note scopes are out of scope for v1. Every rule below is
the engine's; shells only render. → `crates/futo-notes-sync/src/pairing/`

- A server can pair iff its capability document (`GET /`) carries `"pairing": {"version": 1}`; `server_info` reports that with the server's version (verbatim, empty when absent). → `server_info`
- `create_invite` refuses with `ServerTooOld` before creating anything on a server that cannot pair.
- An invite link is `{server}/pair/{token}#{secret}`: a 43-character base64url token the server stores only as a hash, and a 43-character base64url secret the server never receives. → `crates/futo-notes-core/src/e2ee/invite.rs`
- The invite carries the vault key sealed with AES-256-GCM under HKDF-SHA256(secret, info `futo-notes invite v1 wrap`), the token bound in as associated data; a golden vector computed by an independent implementation pins the bytes. → `e2ee/invite.rs` `sealing_matches_an_independent_implementation`
- A pasted link is parsed after trimming whitespace and one layer of matching quotes; anything else that is not exactly that shape is `LinkInvalid`, with no request sent.
- An invite grants read or read/write access to the whole vault, works once, and expires after `INVITE_MINUTES` (30) unused.
- Redeeming answers alike for an unknown, used, cancelled, or expired invite: `InviteInvalid`.
- A sealed key that does not open after redemption is a `Crypto` error, and the session the server just created is logged out rather than left on the person's list.
- A redeemed credential connects with `SyncSession::connect_hosted` (`PairedCredentials::into_hosted`), exactly like a hosted vault: no password, no key derivation.
- On a server whose capability document says `"blob_storage": "regional"` (hosted), redemption also yields the `storage_refresh_token` a hosted sign-in gets; the agent keeps it in a secret store and connects with it, so its blobs move through the region's storage like the app's. A regional server that hands none is `ServerTooOld`, and the session it created is logged out. → `pairing/redeem.rs`
- The invite, status, cancel, list, and remove calls work over either kind of connected session: a self-hosted password login, or a hosted sign-in (`connect_hosted`). → `pairing/access.rs`
- Session refusals map to what a shell acts on: 403 is `Forbidden`, a transport failure is `Network`, and a 401 depends on how the session signed in: `AccessRemoved` for a password session (its token expired; the shell signs in again with the stored password and retries once), `SignInAgain` for a hosted one (the hosted "sign in again" state; never a password retry).

> **Gap:** on hosted, a read agent's sync that has a local change to push gets storage's `403 write_not_allowed`, which the storage broker takes for a lapsed subscription: the cycle reports `write_refusal: SubscriptionRequired` (a synthesized 402) rather than a read-only refusal, which `futo-notes sync` passes on to the agent as `writeRefusal: subscriptionRequired` (`apps/cli/src/commands/sync.rs`). The note never reaches the account. → `server/storage_token/writes.rs`, observed by `tests/hosted_agent_pairing.rs`

- `access_list` returns the account's live sessions (devices and agents, most recently used first) and its unused invites (newest first). One `GET /api/sessions` client serves both server kinds; a hosted server from before pairing, which sends no `kind` or `access`, reads as full-access devices, and one with no invites route (404) still yields its sessions, with no invites and `pairing: false` on the list. Each row carries `current` (the asking session) and `removable`: agents always; devices only over a hosted session (a self-hosted password device would silently sign back in).
- On hosted, Devices & access replaces the account's devices list; there is no second list. A row is removed with `HostedSetup::revoke_session`: the server revokes the session and its storage refresh token, and removing this device's own session signs this device out exactly as sign-out does (`RevokeOutcome::SignedOut`). → `hosted/account.rs`
- `remove_access` ends a `removable` session other than this device's own; anything else is `Forbidden`, and a session already gone counts as removed. It is the self-hosted remove.
- `invite_status` reports pending, used (with the session it created, while that exists), cancelled, or expired; `cancel_invite` on an invite that is no longer pending is not an error, and it answers with the invite's status after the cancel: `Cancelled`, or `Used` (with its session) when redemption won the race. A cancel that fails is an error, and the invite screen stays.
- Each shell sets a device identity once at startup (`set_device_identity`); every later password or dev login sends it as `device_name`/`device_id`, trimmed and cut to 100 characters, so Devices & access names the device and the server keeps one session per device. Older servers ignore both fields.

Guarding tests: `crates/futo-notes-sync/src/pairing/tests/` (in-process stub of
the routes), `crates/futo-notes-core/src/e2ee/invite.rs`, the end-to-end
`apps/cli/tests/pairing.rs` against a pairing-capable self-hosted server, and
`crates/futo-notes-sync/tests/hosted_agent_pairing.rs` against the hosted test stack.

### In the apps

- The self-hosted Sync settings, while connected, show a **Your server** group (the server's version verbatim, or "Unknown", and a link to the server's update instructions) and an **Access** group with "Pair a device or agent" and "Devices & access" with its count. Neither group shows while disconnected. On a hosted account the account card shows the **Access** group only (the server is the hosted service), over the hosted session. → `ServerAccessGroups.svelte` _(desktop)_, `PairingAccessSection.swift` _(iOS)_, `SyncServerAccess.kt` _(Android)_
- On a server that cannot pair, the pair row is disabled and a notice says the server needs updating, with the same update link; nothing else about sync changes.
- Pairing asks one question, read or read and write (all notes; read and write preselected), then creates the invite. The prompt the person copies names the CLI, the two commands to run, that the link works once, its expiry in minutes, and the access it gives. → `sync.pairing.promptRead` / `promptWrite`
- The invite screen shows the prompt, Copy (which reads "Copied" briefly), a live countdown to the server's expiry, and Cancel invite. It checks the invite every 2 seconds while shown; leaving the screen does not cancel the invite.
- When the invite is used, the screen becomes "Invite used": the name the agent gave (verbatim), its access, and the time and IP address tagged as what the server saw, with Done and Remove access. An invite that expires unused says so and offers a new one.
- Devices & access lists the person's devices (this one marked), their agents with access and last use, and unused invites with their minutes left and Cancel. An agent opens to its details and Remove access, which asks first and says the agent keeps what it already downloaded. Remove is offered exactly on `removable` rows: on self-hosted only agents, on hosted every device and agent, where removing this device signs it out.
- A pairing call that fails with `AccessRemoved` may only mean the app's own password-mode session expired: the app signs in again with its stored password and retries once before showing an error. `SignInAgain` (a hosted session) is never retried: it shows the hosted "sign in again" state. → `withSelfHostedSession` _(desktop)_, `SyncManager.reauthenticateSelfHosted` _(iOS)_, `SyncManager.reauthenticate` _(Android)_
- Every screen and control here is reachable through `just puppet` (`OpenPairing`, `CreateInvite`, `CopyInvitePrompt`, `OpenDevicesAndAccess` / `OpenDevicesAccess`, `OpenAgent`, `RemoveAgentAccess` / `RemoveAccess`, …). → `scripts/puppet-controls-allowlist/`
