# Contributing / Setup

New-hire setup for FUTO Notes. For _how the codebase is organized_ and the
day-to-day rules, read [AGENTS.md](./AGENTS.md) next — this doc only gets your
machine ready.

## 1. Prerequisites

Node + pnpm (version pinned in `.nvmrc`; `npx`/`npm` are not used; run pnpm through Corepack,
`corepack enable`, as CI does: another pnpm version rewrites `pnpm-lock.yaml`), Rust, [just](https://github.com/casey/just)
(`just` lists recipes), the Tauri/WebKitGTK system deps on Linux, and for mobile Xcode or the Android
SDK/NDK/`cargo-ndk`. `just setup` checks them.

## 2. First build

Fetch main, create a sibling worktree (`just wt new <name>`, which installs deps and refuses a name whose
port slot another worktree holds), then `just orient`.

```bash
just setup
just tauri-dev
just verify-run check
```

`--clone-target` (cloning the Rust cache) is opt-in because even reflinks walk the cache and can stall
the workstation. If a fresh worktree or SSH shell cannot find Node/just, start
with `bash scripts/dev-env.sh --install just setup` and wrap later SSH commands with
`bash scripts/dev-env.sh`.

## 3. Environment variables

None are needed to build. Workflow-specific ones (release, Zulip, sync tests, signing) are in
[`.env.example`](./.env.example).

## 4. Claude Code setup (optional)

Shared config lives in `.claude/` (skills, workflows, `settings.json`, hooks wired to `scripts/hooks/`);
`/release`, `/verify` and `/zulip` need `GITLAB_TOKEN` / `ZULIP_API_KEY`. Personal overrides go in
`.claude/settings.local.json`.

Optional third-party skills: `just skills-swift` restores the Swift references and `just skills-link`
links the `skills-lock.json` skills (not vendored) into `.claude/skills/`. Never commit those links:
`.agents/` is gitignored, so they dangle in fresh clones (`just check-agent-docs` fails on one).

To drive the app from Claude Code, `cp .mcp.json.example .mcp.json` (gitignored); the playbook is the
`/verify` skill's `references/desktop.md`.

## 5. Sync server (for sync tests only)

Nothing to set up: `just test-cross-platform` and `just qa-server` download the release pinned in
`scripts/sync-server-pin.json`. To test an unreleased server, set `FUTO_NOTES_E2EE_SERVER_REPO` (built
with `go build`) or `FUTO_NOTES_E2EE_SERVER_BIN`.

## 6. Where to go next

[AGENTS.md](./AGENTS.md) for architecture and rules, `docs/spec/` for behavior, `just check` before pushing.
