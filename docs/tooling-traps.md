# Tooling traps

Friction an agent has hit more than once, kept where no recipe or check can say it.

- **`cargo clippy -p <crate> -- -D warnings` fails on other crates' warnings**: the workspace is
  not warning-free and clippy lints path dependencies. `--no-deps` keeps it to the named crate,
  which can carry its own; to check one change, read only the warnings in the files it touched.
- **Doc-tests fail `error[E0463]: can't find crate` after the tests passed**: Cargo releases the
  build-directory lock before `Doc-tests`, and another Cargo run on the same target that recompiles
  a crate in place deletes its `.rlib`. Rerun without cleanup; give concurrent Rust checks separate
  targets. The desktop story tests (`just build-desktop-test`) run `cargo clean -p
futo-notes-tauri`, so a `just test-rust-full` beside them loses that crate's test binary.
- **`scripts/*.test.mjs` are Vitest files**: `node --test` cannot run them; name them to
  `just test-unit`.
- **After switching to a branch that changes `patches/`**, reinstall with `just install`, not raw
  `pnpm install`: an incremental install can link the unpatched package and still succeed.
- **`glab api graphql` turns any `__type`/`__schema` query into full introspection** (about 9 MB in
  `data.__schema.types`): filter that array with `jq`, never print the response.
- **`ssh host cmd args…` re-splits arguments on spaces**: pass one command string (`shlex.join`). A
  heredoc program is the interpreter's stdin, so data piped into the same `python3` never reaches
  it.
- **The CLI under QA**: point `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and `XDG_STATE_HOME` at scratch
  directories; do not move `HOME` under `just cli`, or rustup installs the pinned toolchain
  (1.8 GB) into the fake home.
- **`capture_native_screenshot` is macOS and Windows only**; on Linux `just puppet screenshot`
  returns WebKitGTK's own snapshot.
- **Papercuts are for friction this repo can fix** (a script, recipe, doc, skill, hook or test
  config here). Resolve an entry owned elsewhere with
  `papercuts resolve <id> --note "not fixable here: <who owns it>"`.
