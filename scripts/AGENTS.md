# AGENTS.md — scripts/

The justfile is the invocation authority: add a recipe for a new script rather than teaching a raw `node` invocation (`ci-*` scripts run where there is no `just`, so they get none). Each script's header comment is its spec, often naming a past failure: read it before changing behavior.

- **A gate that can be green while a violation exists is worse than no gate** (gates were the culprit five times; history in `gate-redproofs.mjs`'s header). Adding or changing a gate means adding a red-proof there and running `node scripts/gate-redproofs.mjs --include-cargo`: green on a pristine checkout, red on a seeded violation *named in the output*.
- **A new allowlist entry is a decision, not a fix.** Each entry carries a written justification; widening one to get green is what the gate exists to make visible.
- `qa-target.mjs` is the only sanctioned way to turn a port or PID into something you may drive.
- Make a test's temp directory with `tempDir(prefix)` from `lib/test-temp-dirs.mjs`; Vitest fails the run if a test leaves anything in `TMPDIR`.
