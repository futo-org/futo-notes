# Rust build and lockfile troubleshooting

Use the owning crate manual and `just` recipes for verification. Cargo's package cache and
build-directory locks protect concurrent writes; a waiter is not evidence that its owner hung.

## A parallel check waits for the build directory

`Blocking waiting for file lock on build directory` means another Cargo invocation owns the
selected target directory. Wait for that invocation, or run the independent Rust check with a
separate target:

```bash
CARGO_TARGET_DIR="$PWD/target/parallel-review" just test-rust-full
```

Choose a task-specific child path and keep it for the task. Worktrees created with `just wt new`
already have separate target directories unless an exported `CARGO_TARGET_DIR` overrides them.
Do not stop another task's process to obtain its lock. This override is for Rust test/build
recipes; app QA launchers can require the repository's ordinary `target/debug` path.

## Doc-tests fail E0463 after the tests passed

Cargo releases the build-directory lock when compilation ends, so the `Doc-tests` step of a
`cargo test` runs unlocked. Another Cargo invocation on the same target directory that recompiles
a crate in place deletes its `.rlib` first, and rustdoc then fails with `error[E0463]: can't find
crate for ...` or `extern location for ... does not exist`. A crate recompiles in place after a
source edit, or when the two shells differ in an environment variable a build script tracks
(`CC`, `CFLAGS`, `CPATH`, `LIBC_BUILD_VERBOSE`; a `libc` rebuild recompiles the crypto crates above
it). Rerun the failed command without cleanup; give concurrent Rust checks separate targets as above.

## Pin the ICU provider before its constrained locale core

If `icu_provider` is locked to 2.3.0, it requires `icu_locale_core = "^2.3.0"`; trying
to pin the locale core to 2.2.0 first fails. Downgrade the parent first:

```bash
cargo tree -i icu_locale_core
cargo update -p icu_provider --precise 2.2.0
cargo update -p icu_locale_core --precise 2.2.0
```

Inspect the reverse dependency tree and the resolver error for other parents constraining the
core. Adjust those parents compatibly before retrying; do not loosen their declared requirements
or update unrelated packages to silence the conflict. These versions reproduce the historical
report; the repository currently already locks both packages to 2.2.0. Review the lockfile diff and
run the owning verification chain after any dependency change.

See Cargo's [package update rules](https://doc.rust-lang.org/cargo/commands/cargo-update.html).
