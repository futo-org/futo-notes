## Agent pairing (self-hosted)

A person connected to a self-hosted server in password mode can let one more
client in — typically a coding agent running the `futo-notes` CLI — with a
one-time invite instead of the password. Creating the invite is the approval;
the app need not be open when it is redeemed. Hosted mode and folder or note
scopes are out of scope for v1. Every rule below is the engine's; shells only
render. → `crates/futo-notes-sync/src/pairing/mod.rs`

- A server can pair iff its capability document (`GET /`) carries `"pairing": {"version": 1}`; `server_info` reports that with the server's version (verbatim, empty when absent). → `server_info`
- `create_invite` refuses with `ServerTooOld` before creating anything on a server that cannot pair.
- An invite link is `{server}/pair/{token}#{secret}`: a 43-character base64url token the server stores only as a hash, and a 43-character base64url secret the server never receives. → `crates/futo-notes-core/src/e2ee/invite.rs`
- The invite carries the vault key sealed with AES-256-GCM under HKDF-SHA256(secret, info `futo-notes invite v1 wrap`), the token bound in as associated data; a golden vector computed by an independent implementation pins the bytes. → `e2ee/invite.rs` `sealing_matches_an_independent_implementation`
- A pasted link is parsed after trimming whitespace and one layer of matching quotes; anything else that is not exactly that shape is `LinkInvalid`, with no request sent.
- An invite grants read or read/write access to the whole vault, works once, and expires after `INVITE_MINUTES` (30) unused.
- Redeeming answers alike for an unknown, used, cancelled, or expired invite: `InviteInvalid`.
- A sealed key that does not open after redemption is a `Crypto` error, and the session the server just created is logged out rather than left on the person's list.
- A redeemed credential connects with `SyncSession::connect_hosted`, exactly like a hosted vault: no password, no key derivation.
- Session refusals map to what a shell acts on: HTTP 401 is `AccessRemoved`, 403 is `Forbidden`, a transport failure is `Network`.
- `access_list` returns the account's live sessions (devices and agents, most recently used first, the asking session marked `current`) and its unused invites (newest first).
- `remove_access` ends an agent's session. It refuses a device session client-side with `Forbidden` (a password-mode device would silently sign back in), and a session already gone counts as removed.
- `invite_status` reports pending, used (with the session it created, while that exists), cancelled, or expired; `cancel_invite` on an invite that is no longer pending is not an error.
- Each shell sets a device identity once at startup (`set_device_identity`); every later password or dev login sends it as `device_name`/`device_id`, trimmed and cut to 100 characters, so Devices & access names the device and the server keeps one session per device. Older servers ignore both fields.

Guarding tests: `crates/futo-notes-sync/src/pairing/tests.rs` (in-process stub of
the routes), `crates/futo-notes-core/src/e2ee/invite.rs`, and the end-to-end
`apps/cli/tests/pairing.rs` against a pairing-capable server.

### In the apps

- The self-hosted Sync settings, while connected, show a **Your server** group (the server's version verbatim, or "Unknown", and a link to the server's update instructions) and an **Access** group with "Pair a device or agent" and "Devices & access" with its count. Neither group shows while disconnected. On a hosted account the account card shows the **Access** group only (the server is the hosted service), over the hosted session. → `ServerAccessGroups.svelte` _(desktop)_, `PairingAccessSection.swift` _(iOS)_, `SyncServerAccess.kt` _(Android)_
- On a server that cannot pair, the pair row is disabled and a notice says the server needs updating, with the same update link; nothing else about sync changes.
- Pairing asks one question, read or read and write (all notes; read and write preselected), then creates the invite. The prompt the person copies names the CLI, the two commands to run, that the link works once, its expiry in minutes, and the access it gives. → `sync.pairing.promptRead` / `promptWrite`
- The invite screen shows the prompt, Copy (which reads "Copied" briefly), a live countdown to the server's expiry, and Cancel invite. It checks the invite every 2 seconds while shown; leaving the screen does not cancel the invite.
- When the invite is used, the screen becomes "Invite used": the name the agent gave (verbatim), its access, and the time and IP address tagged as what the server saw, with Done and Remove access. An invite that expires unused says so and offers a new one.
- Devices & access lists the person's devices (this one marked), their agents with access and last use, and unused invites with their minutes left and Cancel. An agent opens to its details and Remove access, which asks first and says the agent keeps what it already downloaded. A device row has Remove only where the server lets it be signed out (hosted); removing this device's own row on hosted signs it out as Sign out does. A hosted session the server refuses says "sign in again" and is never retried with a password.
- On a self-hosted server, a pairing call that fails with `AccessRemoved` may only mean the app's own password-mode session expired: the app signs in again with its stored password and retries once before showing an error. → `withSelfHostedSession` _(desktop)_, `SyncManager.reauthenticateSelfHosted` _(iOS)_, `SyncManager.reauthenticate` _(Android)_
- Every screen and control here is reachable through `just puppet` (`OpenPairing`, `CreateInvite`, `CopyInvitePrompt`, `OpenDevicesAndAccess` / `OpenDevicesAccess`, `OpenAgent`, `RemoveAgentAccess` / `RemoveAccess`, …). → `scripts/puppet-controls-allowlist/`
