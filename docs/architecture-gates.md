# Architecture gates

Fast, offline, static repository checks. `just arch-gate` runs them; `just check` includes it.
The `check:arch-gate:portable` script in `package.json` owns the list (`check:arch-gate` adds the
cargo sync-contract test); the justfile and CI both call it, so add or remove a gate only there. Each
gate must observe something no other gate does: extend the owning gate rather than add a second.
They are structural scans, not proofs of runtime behavior (command reachability sees only literal
`invoke("name")` calls; drift finds new copies only where a scan pattern is registered).

Fixing failures: remove the offending command, import or duplicate before adding an exception. An
allowlist entry needs a concrete reason, and stale entries fail. Genuinely duplicated cross-platform
logic is registered in `scripts/drift-registry.json` with `partial`/`unlocked` stated honestly.

## QA input safety

On 2026-08-10 a QA agent sent real OS keystrokes to a PID it found by process name. Every build
ships the same binary name, so it hit the user's production app on a real sync-connected vault.
`scripts/qa-target.mjs` is the only sanctioned way to turn a port or PID into a drivable desktop
target; it fails closed (exit 3) for installed bundles, release builds, sibling worktrees, or any
instance whose vault it cannot prove isolated, and offers no OS input. `check-qa-input-safety` keeps
the technique out of instruction files; its allowlist pins exact lines. An agent improvising OS input
from memory is only discouraged, not prevented.

## Red-proofs

A gate that silently does nothing is worse than none (six commits fixed guards that stepped over real
violations while reporting success). When adding or changing a gate, seed one violation and confirm it
exits non-zero and names what it found: an exit code alone is not evidence. Add the proof to
`scripts/gate-redproofs.mjs` in the same change and run
`node scripts/gate-redproofs.mjs --include-cargo` (`pnpm run check:gate-redproofs` runs the portable
proofs). It is deliberately not on every `just check`.

## Not here: the dependency vulnerability scan

`node scripts/audit.mjs` (cargo audit, `pnpm audit --prod`, Trivy over the Android lockfile) needs the
network, so it is not an offline gate. It fails only on a vulnerability in shipped code; dev/build-only
crates are listed as `unshipped`, and unmaintained/unsound warnings do not fail. CI `test:audit` is
`allow_failure: true` and deliberately absent from `release:gate.needs` (documented exception to M14):
advisories appear when the database moves, not when our code does. Making it blocking is a product
decision.

Acknowledgments live in `[advisories] ignore` in `.cargo/audit.toml` and `auditConfig.ignoreGhsas` in
`pnpm-workspace.yaml`. An id there says a person looked and decided it is fine to ship, so never add
one on anyone else's behalf or to go green; the normal fix is the bump. Use it only for an advisory
with no fixed release that does not reach users, with a comment saying whether it ships, how it goes
away, and who owns it. `audit.mjs --fix` removes entries the audits no longer report, along with
their comments; it is manual because a wrong "no longer detected" would delete hand-written analysis.

## Not here: warn-only and localization checks

`check-puppet-verbs` and `check-puppet-first` run in CI `test:puppet-gates` (`allow_failure`, absent
from `release:gate.needs`, by design); see `docs/agents/justfile-notes.md`. `audit:languages`
(`test:localization-audit`) is blocking and in `release:gate.needs`.
