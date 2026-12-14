# futo-notes-agent

The chat agent: one OpenRouter chat-completions loop over the local note engine, with read tools
(search, list, read), one approval-gated write tool (`propose_changes`), apply and undo. Experimental.
The iOS app reaches it through `futo-notes-ffi`; the example runner is for development only.

Depended on only by `futo-notes-ffi`. Never a dependency of core, model, sync or license.
It uses `futo-notes-sync` for one thing: `bundled_roots_client_config`, the TLS setup the license
call uses. Sync must never depend on this crate.

## Modules

- **`config.rs`, `error.rs`, `event.rs`**: the public value types. `AgentEvent` is everything a
  shell can observe; `AgentError` is API misuse only (a failed run is an `Error` event, not an `Err`).
- **`session.rs`**: `AgentSession`, the public entry points. Every method returns at once except
  `undo` and `resolve_link`, which block on store I/O. Runs are tasks on the runtime handle given to `open`.
- **`run.rs`**: the loop: model call, tools, next call; the call-limit pause; cancellation; the
  continuation after approval or rejection.
- **`conversation.rs`**: the saved conversation (JSON, `version` 1), including the repair of a
  snapshot taken mid-run. The API key is never in it.
- **`prompt.rs`**: the default system prompt and the system message.
- **`openrouter/`**: `request.rs` builds the body, `stream.rs` parses the SSE stream and classifies
  failures, `models.rs` lists the zero-retention models, `mod.rs` holds the wire types and the client.
- **`tools/`**: tool schemas and the three read tools. Each result is capped by construction.
- **`web/`**: `web_search` (SearXNG JSON API) and `fetch_page` (one page as text). `address.rs` is
  the public-address rule, `html.rs` the HTML-to-text step (`htmd`), `mod.rs` the seen-URL rule.
  Offered only while `AgentConfig::searxng_url` is non-empty (`DEFAULT_SEARXNG_URL`, empty for now).
- **`proposal/`**: `validate.rs` turns the model's arguments into operations (every error collected),
  `apply.rs` applies and undoes through the store, `diff.rs` makes the card's line diff.
- **`examples/chat.rs`**: the Mac command-line runner (see below).
- **`examples/chat_stand.rs`**: scripted OpenRouter stand-in on 127.0.0.1. A debug iOS build launched with `FUTO_CHAT_BASE_URL=<printed url>` talks to it instead of OpenRouter (debug-assertions builds only).
- **`tests/`**: the seam tests, and the scripted OpenRouter stand-in they share.

## Rules that are easy to break here

- **Note mutations go through the store's `apply_guarded`.** Never read, decide, then write: a check
  then a separate write has no gate. Never write files from this crate.
- **The API key lives in `AgentConfig` only.** It is never serialized, logged or put in an error.
- **Every request carries the zero-retention `provider` block** and is never retried without it.
- **`fetch_page` opens only a URL already seen** in the conversation (user message, search result,
  link on a fetched page; `Conversation::seen_urls`), and connects only to public addresses: its
  client resolves names itself and every redirect hop is checked. Never relax either to make a page
  load; they are what keeps injected page text from sending notes out in a URL.
- **An edit needs a prior read.** `propose_changes` refuses an edit of a note the model has not
  read in this conversation, or one that changed since. Proposals show the user a diff and change
  nothing until `approve`.
- **Engine calls inside a run go through `spawn_blocking`.** The store uses std mutexes and file I/O.
- **Events are pushed in state order**, from the one emitter task; no public method calls the listener directly.
- No `println!`/`eprintln!` outside the example runner.

## Runner

`cargo run -p futo-notes-agent --example chat -- --notes <dir> [--model <id>] [--conversation <file.json>] [--searxng <url>]`

- The key comes from `OPENROUTER_API_KEY` in the environment, never from a file or argument.
- It takes the notes folder explicitly and has no default. It refuses (exit 2) the real vault
  (`~/Documents/futo-notes`), a folder above or inside it, and any path with a `futo-notes` component.
  Point it at a scratch copy outside this repository.
- `--searxng <url>` (or `FUTO_CHAT_SEARXNG_URL`) turns on the web tools against that SearXNG
  instance, which must allow `format=json`.
- Commands: a plain line sends; `/approve`, `/reject [reason]`, `/continue`, `/stop`,
  `/undo <proposal-id>`, `/models [filter]`, `/model <id>`, `/save <file>`, `/quit`.

## Verification

- `cargo test -p futo-notes-agent` runs the seam tests: the session against a real temp vault and a
  scripted local server that speaks OpenRouter's SSE. Expected values are literals. No test needs a key or the network.
- `cargo clippy -p futo-notes-agent --all-targets` covers the tests and the example.
- Streaming against the real provider is checked by hand with the runner on a cheap model.
