# QA session protocol

Read this before provisioning or driving an app in any QA workflow.

## Isolation

- **One session per worktree.** Testing a different MR means a different worktree (`just wt new`;
  its `target/` starts cold, so run `just qa-clone-target <worktree>` from the warm checkout).
  The worktree path hashes to a slot that derives ports, the pooled device and the sync server;
  `just ports` prints the map. Shell variables do not persist between Bash calls, so re-derive
  them in each block: `eval "$(node scripts/lib/slot.mjs env)"`.
- **Devices:** `just qa-claim [ios|android|all]` claims this worktree's pooled device (wiping the dev
  app's data if another worktree had it) and prints the exports; set them in every block that runs
  anything but `just puppet` against a device. Driving a device you did not claim is how two
  sessions end up install-thrashing one emulator.
- **The one thing not keyed on the worktree** is the user's installed release app, on their real
  vault. Resolve desktop targets only via `node scripts/qa-target.mjs` (M24).
- Within one worktree, iOS, Android and desktop builds share `target/`: "Blocking waiting for file
  lock on build directory" is queueing, not a hang.

## Two hard rules for driving apps under QA

Both were learned by damaging the user's real data. Brief every leg on both.

1. **Drive the desktop app only with `just puppet`; a bridge JS read passes an explicit
   `appIdentifier`.** Never `osascript`/System Events keystrokes, never
   `cliclick`, never any other OS-level input — and never brief an agent to
   (a QA ledger once did). Every build shares the
   process name `futo-notes-tauri`, so a lookup by process name or unix id
   once resolved to the installed production app, and a Cmd+Z landed in the user's live vault.
2. **Never write into a shared vault.** A leg's test vault lives under its own worktree's
   `FUTO_NOTES_DATA_DIR`: never the user's notes (M3), never the machine-global `fake-notes`.

## Isolation traps (brief every agent up front)

1. **Slot collision** at ~5 concurrent worktrees: `just tauri-dev` refuses the second desktop
   launch for a slot, so run the colliding worktree's desktop leg in a later wave. With more than
   one Tauri app connected, an unqualified MCP call lands on the last-connected one: always pass
   `appIdentifier: <port>`.
2. **Cross-platform sync tests are per-worktree isolated** but run real clients; under heavy
   parallel load a timing failure is load, not a sync defect. Say so.
3. **`server_integration` needs `AUTH_MODE=dev`**, while `just qa-server` runs `AUTH_MODE=password`.

## Provision a leg

Pre-build before handing a leg to an agent, and never give two concurrent legs one device. For
sync, `just qa-server` (SQLite, no Docker) holds one singleton account in password mode: every
connected client merges into that vault, so separate unrelated stories by server, not by email.
Brief a leg with commit, worktree, platform, device exports, desktop `appIdentifier`, surfaces,
server details, seeded data and an absolute ledger path.

## Execute and record

Derive stories from `docs/spec/<surface>.md`; a known `> **Gap:**` is SKIP-gap, not a new defect.
Every verdict is a ledger row appended at once: story id, spec line, PASS / FAIL / BLOCKED /
SKIP-gap, evidence path, one-line note. A PASS needs rendered UI, disk contents or logs that prove
it. Before FAIL, try to refute it (clean state, counter-probe, another reading of the spec) and
record the attempt. Report regressions as bugs; never change product behaviour during QA.

## Reusing a prior pass's evidence

A prior ledger is an input to a leg, never a substitute for one.

- Reuse needs a byte-identical head SHA and a cited carry-over:
  `PASS (carried over, 2026-08-07 pass, head sha unchanged)`. An uncited carry-over is
  indistinguishable from fresh evidence.
- Never reuse a story left BLOCKED, flaky, void, retracted or "lower confidence": it gets fresh
  work or the MR is NO SHIP.
- **An unchanged branch is not an unchanged merge result.** Re-run anything that could interact
  with what landed on main since.

## Cross-client sync smoke

Connect this worktree's clients to one isolated server (desktop and iOS simulator use loopback,
Android emulator `10.0.2.2`, physical devices the host's LAN address). Create a distinctive note on
A, verify it on B, edit on B, verify the edit returns to A; read disk as well as the UI. Server
content the brief did not declare is an isolation collision: report it.

## Teardown

Release only what this session owns. `just qa-release --shutdown` frees the worktree's devices and
stops its sync server; when sibling agents share the worktree, name your platform
(`just qa-release android`), which never stops the server. Stop desktop instances with
`just qa-target kill` or the PID this session started. Use `just qa-server-stop --drop` only for
data this session created. Never recursively delete a target cache as incidental cleanup.
