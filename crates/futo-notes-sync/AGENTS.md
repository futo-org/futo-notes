# AGENTS.md — Sync Engine

Root `AGENTS.md` and `docs/spec/sync.md` apply. This crate owns connection/session state,
push/pull planning, conflicts, checkpoints, the SSE live loop, and the hosted setup sequence
(`hosted/`: OIDC sign-in, the account and its region, billing, the three vault doors, sign
out, and the URLs of the server's FUTO account pages). It also owns agent pairing
(`pairing/`: invites, redemption, Devices & access, and the device identity sent on login). Shells
project all of it; they never hold an ordering rule of their own.

## CRITICAL invariant

Every trigger is push-first: dirty local edits are PUT before any pull writes disk. Never weaken
this ordering to fix a test. `SyncSession` owns mutually exclusive cycles and live-sync lifecycle;
shells project it rather than reconstructing the protocol.

In-app renames keep identity through the rename journal (`futo_notes_core::files::rename_journal`,
#214): `src/sync/push/local_renames.rs` claims committed intents under the vault guard, binds the object
before rekeying, and acknowledges only after the PUT landed and the checkpoint saved. The push
scan takes no guard, so any claim decision that depends on absence re-checks disk under it.

## Verification

- Any change: `just test-sync`. It runs every ordinary test through the pinned,
  checksum-verified nextest runner (slow after 30s, named failure after 120s,
  up to 5s termination grace), then runs Cargo doctests explicitly. Server-only
  tests remain ignored here; the real-server command below selects them serially.
  `just test-rust-full` and CI use the same sync route while retaining other crates'
  Cargo test/doctest coverage. `just test-sync-timeout-proof` proves the actual
  policy with a deliberately deadlocked test; allow about two minutes.
- Protocol/engine change: add a scenario under `tests/cross-platform-sync/`, register it in
  `scenarios` in `tests/cross-platform-sync/scenario-registry.mjs`, then run `just test-cross-platform`.
- Server-contract change: `just test-sync-integration` (`node tests/sync-integration.mjs`). It
  starts isolated servers on this worktree's own ports, runs `server_integration` + `sse_live`
  against them, and stops them by PID — never the `:3005` demo server, never elitedesk, never
  production. Extra arguments go to the test binary.

  `server_integration.rs` needs one DEV-mode server (`$FUTO_TEST_SERVER`); the runner starts it.

- SSE changes are covered: the runner includes `sse_live`.
- Hosted-flow change: `just test-sync` runs every hosted scenario against an in-test stub of the
  hosted contract (`tests/hosted_setup.rs`), which is what CI gets today. Then run the same
  scenarios against the hosted test stack a futo-notes-server release ships (`api`, `storage`,
  `mock-oidc` and a compose bundle, described in that repo's "Hosted test stack" doc). Start
  it with the bundle's `hosted-stack.sh up`, export the `HOSTED_STACK_*` lines it prints, then:

  ```bash
  cargo test -p futo-notes-sync --test hosted_stack --test hosted_agent_pairing -- --ignored
  ```

  A scenario lives once, in `tests/hosted_scenarios/`, and both runners call it; the `stub_`
  ones steer the stub into faults and run there alone. `tests/hosted_agent_pairing.rs` (agent
  invites on hosted) has no stub twin: it runs against the stack only. The stack's ports (3125, 3115-3117, 8192,
  15532, 19000) are fixed per machine, so check them with `lsof` before `up`. The stub goes away
  when `scripts/sync-server-pin.json` pins a release with the hosted bundle (plan M3).

- Crypto, merge, conflict, or tombstone work uses `/sync-adversarial` and merits `/slow-review`.

Update `docs/spec/sync.md` with behavior and name the guarding test/scenario.
