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
