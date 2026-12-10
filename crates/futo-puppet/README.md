# futo-puppet

The `futo-puppet` CLI behind `just puppet`: one process per call that drives and reads a
running debug build (desktop, iOS or Android) and prints a receipt. How to use it is the
`puppet` skill (`.claude/skills/puppet/SKILL.md`); `src/main.rs` documents the transports.

The crate is a client only. Verbs, reads and the element outline come from the in-page
engine in `src/app/puppet/` (its own Vitest tests); the shells' debug listeners are
`apps/tauri/src-tauri/src/puppet_input.rs`, `apps/ios/Sources/App/PuppetServer.swift` and
`apps/android/app/src/debug/java/com/futo/notes/puppet/PuppetServer.kt`. A new user action is
a verb in that engine, not a special case here. A desktop target is accepted only through
`scripts/qa-target.mjs` (docs/rules.md M24); never resolve one another way.

Receipts are the product: keep them short and ordered most important first. Unit tests live
in `src/tests/` and `tests/`; they need no app or device. Windows has its own process lookup
behind `cfg(windows)`.

Run `cargo test -p futo-puppet`. A change to verbs or instruction text also runs
`just check-puppet-verbs`, `just check-puppet-first` and
`pnpm exec vitest run scripts/check-puppet-verbs.test.mjs scripts/puppet-receipt-hook.test.mjs`.
