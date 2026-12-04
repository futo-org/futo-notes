# AGENTS.md — Sync Engine

`docs/spec/sync.md` applies. Shells project sync state; they never hold an ordering rule of their own.

## CRITICAL invariant

Every trigger is push-first: dirty local edits are PUT before any pull writes disk. Never weaken this ordering to make a test pass.

Renames keep identity through the rename journal: claim committed intents under the vault guard, bind the object before rekeying, acknowledge only after the PUT landed and the checkpoint saved. The push scan takes no guard, so a claim decision that depends on a file's absence re-checks disk under it.

## Verification (none of this is in `just check`)

- Any change: `just test-sync`.
- Protocol/engine change: add a scenario under `tests/cross-platform-sync/`, register it in `tests/cross-platform-sync/scenario-registry.mjs`, run `just test-cross-platform`.
- Server-contract or SSE change: `just test-sync-integration`.
- Hosted-flow change: after `just test-sync` (in-test stub), start the server release's hosted test stack (`hosted-stack.sh up`; its ports are fixed per machine, check them with `lsof` first), export the `HOSTED_STACK_*` lines, then `cargo test -p futo-notes-sync --test hosted_stack -- --ignored`.
- Crypto, merge, conflict or tombstone work: `/sync-adversarial` and `/slow-review`.
