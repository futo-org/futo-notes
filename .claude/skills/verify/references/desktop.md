# Desktop — web fast path and the Tauri app

The web dev server is faster but stubs every Tauri command; the Tauri app is the real thing. When
in doubt, use Tauri. To **act** in either, use the `puppet` skill. The debug build's MCP bridge
stays for JS evaluation, never for input.

## CRITICAL — never send OS-level input, never resolve the app by name (M24)

The user's installed release app runs on this machine, on their real vault (live E2EE sync).

- **OS-level input** (AppleScript UI scripting, `cliclick`, `xdotool`) is
  delivered to whatever window has focus, not to the process you picked. On 2026-08-10 real Cmd+Z
  keystrokes sent this way landed in the production app. If `just puppet` cannot do it, the story
  is BLOCKED, not "worth one keystroke".
- **Name/PID lookup.** Every build, release included, ships the binary name `futo-notes-tauri`.
  The only sanctioned resolver is `node scripts/qa-target.mjs list|port|pid|kill`; exit 3 means
  stop, not "try harder".

On BSD/macOS, `find -newermt` with a **relative** time ("-24 hours") silently matches nothing, so
a vault-safety check written that way reports a false all-clear. Use `touch -t <absolute stamp>
/tmp/ref` plus `find … -newer /tmp/ref`.

## Web (CSS/markdown-only fast path)

Only for changes that behave identically with platform stubs. `pnpm run dev -- --port N` does NOT
work (pnpm hands vite the literal `--`); use `node scripts/build-editor-wasm.mjs && pnpm exec vite
--port $WEB_VITE_PORT --strictPort` (bare vite skips generating the editor and note-rules wasm).
`agent-browser` drives it (run it with no args for its commands).

Behind a preview service that proxies a host IP, start `just web-diagnostic --host 0.0.0.0
--strictPort` and use the service's HTTPS URL: raw HTTP on a host IP is not a secure context,
`crypto.randomUUID` is missing and the app renders blank even while Vite answers 200. Check
`window.isSecureContext` before measuring.

## Tauri desktop (the default)

`just tauri-dev` isolates the vault under the worktree's `.tauri-data/` and holds a machine-wide
slot lease. After a hard kill, a stale-lease error names the file and prior PID: confirm that PID
is gone before removing that one file. To serve a Tauri dev binary you launched yourself, pass
`--host 127.0.0.1 --port <its port>`: Vite's default `localhost` listener can bind only IPv6 `::1`,
which leaves the window blank. Keep a leg's scratch (a CLI vault, `XDG_*` or `TMPDIR`) outside the
worktree: the dev server watches it and a write there can reload the webview, dropping the
`window.__*` probes. Once a parent component (`NoteWorkspace.svelte`, `NotesShell.svelte`)
hot-reloads, later edits under `src/features/editor/desktop/` stop reaching the running editor, and
after such a reload `state.editor` can read `{"ready":false}` with editor verbs refused: reload the
page (touching `src/main.ts` forces one) or reopen the note (`GoHome`, then `OpenNote`) before
trusting a dev-loop check.

### Launch (or reuse a running instance)

`just puppet look` answering means this worktree's app is already up. Otherwise, with Bash
`run_in_background` (first build ~60 s, rebuilds ~20 s):

```bash
WORKTREE_ROOT="$(git rev-parse --show-toplevel)"; eval "$(node "$WORKTREE_ROOT/scripts/lib/slot.mjs" env)"
TAURI_LOG="/tmp/tauri-verify-${SLOT}.log"
(cd "$WORKTREE_ROOT" && FUTO_QA_EPHEMERAL_SECRETS=1 just tauri-dev) > "$TAURI_LOG" 2>&1
```

### Discover the MCP bridge port

Only MCP tools need it (`just puppet` finds the app itself). The plugin logs it at startup; never
hardcode 9223:

```bash
sed -n 's/.*initialized for .* on [^:]*:\([0-9][0-9]*\).*/\1/p' "$TAURI_LOG" | tail -1
```

### Keychain prompts (macOS)

A rebuilt dev binary has a new signature, so macOS asks for keychain access and the leg hangs on
a dialog nobody answers. `FUTO_QA_EPHEMERAL_SECRETS=1` keeps a **debug** build's sync secrets in
process memory. Sync credentials then do not survive a relaunch: reconnect with `ConnectSync`.
Any other QA launch must set it too; a story about saved-password persistence across a relaunch
must launch without it.

### Bridge reads

Connect `driver_session` (`start`, `port` = the discovered port). A warning that the pinned 0.10
bridge cannot report its version can accompany a working connection: try a synchronous read before
calling it a setup failure.

The bridge's `execute_js` has a **5-second server-side deadline, and the script keeps running in
the webview after it times out**: never assume a timed-out script did not execute, and do not
restart an operation because a call timed out. Start a long operation without returning its
Promise, store its result on `window` (`window.__qaAsyncProbe = {done, value, error}`), and poll
that synchronously. Vite module singletons are importable: `await import('/src/lib/foo.svelte.ts')`
returns the instance the app uses.

### Raw WebSocket fallback

Without registered MCP tools, the bridge is a plain WebSocket on that port: send
`{"id":"r1","command":"execute_js","args":{"script":"…"}}`. The id must be a **string**; a numeric
one is answered with `"id":""` and a client matching on it waits forever.

For CSS work, confirm the edited rule with `getComputedStyle` on the live page before measuring:
a rule in a source file is no evidence it reached the page.

### Screenshots and frame evidence

[desktop capture](desktop-capture.md): screenshots without stealing focus, frame checks, and DOM
versus painted-pixel evidence.

### Cleanup (this worktree only)

Stop the stack you started by its PID or `node scripts/qa-target.mjs kill` (this worktree's
instances only). Never
clean up by process name. `pkill -f vite`, `pkill -f "cargo tauri dev"` and
friends are machine-wide: on 2026-08-19 they took out three peer worktrees silently (M25). An
orphaned debug binary keeps its bridge port and pushes the next launch to the next one.
