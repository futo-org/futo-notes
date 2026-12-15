## Implementation Decisions

### Vocabulary

- A **proposal** is the list of note operations the agent asks to make in one tool call. The glossary reserves "mutation" for the engine's description of a committed change and lists "change set" as a term to avoid, so the agent's request is called a proposal. Applying a proposal produces mutations.
- **Agent** means the loop that calls the model and runs tools. **Run** means the work triggered by one user message, from sending it to the final reply.

### Gating

- The gate has two parts, both required. A compile condition, `FUTO_CHAT`, set the way the hosted-sync condition is: on for Debug and for the TestFlight dogfood archives (default branch, prerelease tags), empty for stable `vX.Y.Z` archives. A stable archive, which is what App Review and the App Store get, compiles none of chat's entry points, none of the dictation code and no microphone usage string.
- A release build with the condition must also be a TestFlight install: MarketplaceKit's `AppDistributor.current` must answer `.testFlight`. Anything else, or an error, hides the feature. The earlier `embedded.mobileprovision` and `AppTransaction` sandbox checks are gone: the first admitted ad hoc and re-signed installs, the second App Review.
- The Experimental section is shown on debug builds and on TestFlight installs of dogfood archives.
- The feature toggle is off by default and stored with the other app settings.
- There is no confirmation dialog when enabling. The toggle has a one-line caption.
- Accepted cost: a stable release candidate installed from TestFlight has no chat, because its archive is the one submitted to the store. The maintainer's requirement is that no one outside TestFlight and debug builds can reach chat, App Review included.

### Platform and layout

- Native iOS only. Android and desktop get nothing.
- The chat button is added to the leading toolbar group of the notes list, beside the sync button, in the phone layout only. The foldable two-page layout does not get the button.
- The chat is a pushed destination on the main navigation stack, not a sheet. A cited note is pushed on top of it.
- Because the chat covers the screen in the phone layout, there is no open note on screen when a proposal is approved.

### Where the code lives

- A new Rust crate owns the agent: the loop, the OpenRouter client, the streaming parser, the tool definitions, the read tools, proposal validation, applying an approved proposal, and undo.
- The crate depends on the local note engine directly and is exposed to the iOS shell through the existing FFI facade.
- The agent must use the same engine instance the shell already holds. A second engine instance on the same vault would have its own lock, list cache and search state.
- The iOS shell owns the screens, the Keychain, the microphone, the speech model, and the approval tap.
- After a proposal is applied, the agent reports the resulting mutations. The shell applies them to its projection verbatim and signals sync once, exactly as it does for a change made by hand (ADR 0001).
- Applying a proposal is one engine-side workflow, not a sequence the shell stitches together. If it needs a compare-then-write step under the engine's lock, that step is added on the Rust side and is not exposed over the FFI (ADR 0001 keeps raw save primitives private).
- The agent crate must not be a dependency of the sync or core crates, and must keep the FFI crate free of the ML runtime the dependency-boundary check forbids.

### The agent loop

- We write our own loop, modelled on Pi's agent core. Embedding Pi was rejected: it is TypeScript and the iOS app has no JavaScript runtime. Existing Rust ports and agent libraries were rejected as unfit, dormant or fast-moving, and none supports approving a batch.
- One provider: OpenRouter's chat-completions API with streaming and tool calls.
- HTTP uses the same client library and bundled-root TLS setup the license activation call uses.
- Each run alternates between one model call and the tool calls it asked for, until the model replies without tool calls.
- A run pauses after 50 model calls and resumes only if the user chooses to continue.
- A run can be cancelled at any point, including mid-stream.
- There is no context compaction. The agent reports context use; when the context is full the request fails and the user starts a new chat.
- No temperature or reasoning-effort controls.

### Crossing the FFI

- The shell creates an agent session from its existing note store object, so both share one engine instance.
- Starting a run is an async call. Progress arrives through a listener callback interface, modelled on the live-sync listener. Callbacks arrive off the main thread and the shell hops to it.
- The events are: reply text, reasoning text, tool call started (name and arguments), tool call finished (raw result), proposal awaiting approval, proposal applied (with mutations), usage for a reply (model, tokens, cost, elapsed time), paused at the call limit, error, and finished.
- Approval is a resume, not a blocking callback. When the model asks for a proposal, the run stops in an awaiting-approval state. The shell later calls approve, or reject with a reason, and the run continues.

### Tools

- **Search notes**: keyword search over the vault using the existing index. Returns note id, title, folder and a snippet.
- **List**: folders, and the notes in a folder.
- **Read note**: the source text of a note by id.
- **Propose changes**: takes a list of operations. This is the only write path.
- **Web search**: OpenRouter's `openrouter:web_search` server tool with the engine pinned to Exa. OpenRouter runs the search inside the model call; the core sees the results only as the reply's `url_citation` annotations. Queries go to Exa under Exa's own retention, outside OpenRouter's zero-retention routing. (Decided 2026-12-14, replacing a FUTO SearXNG instance; a later move of everything to tinfoil.sh is a possible direction.)
- **Fetch page**: one web page as text, links kept, in parts when long. It opens only a URL already seen in the conversation (a user message, a part of a note it read, a web search citation, a link on a fetched page), and only public addresses, so injected text cannot make it send notes out in a URL.
- The web tools are offered whenever chat is on; there is no separate switch for them.
- Operations: create a note (title, folder, content); edit a note (exact find-and-replace against its current source text); delete a note; rename a note; move a note to a folder.
- There is no tag tool. Tags are derived from note text, so a tag change is an edit.
- There are no folder rename or folder delete operations. Creating or moving a note into a missing folder creates the folder, which the engine already does.

### Proposals, approval and undo

- One proposal gets one card and one decision. The choices are Approve all, or Reject with an optional reason that is returned to the model as the tool result.
- There is no "always allow" and there are no per-operation checkboxes.
- An edit must match its find text exactly once in the note's current source text. Otherwise the operation is invalid.
- The card shows deletes, renames and moves by title, edits as a diff, and new notes in full.
- An applied proposal keeps the prior source text of every note it changed or deleted, stored with the conversation.
- Undo reverses the operations in reverse order: an edit is restored, a created note is deleted, a deleted note is recreated, a rename or move is reversed.
- Undo skips any note whose current state no longer matches what the agent left, and reports which notes were skipped.
- A proposal whose apply was cut off by a crash is recovered as a report only: each operation is applied, not applied or "could not tell", and it offers no Undo. Exact text cannot prove a note is still only the agent's after the app was down (an outside writer may have restored an earlier text, written the same one, or replaced the note under another case); every recovery that inferred or replayed ownership let Undo overwrite or delete someone else's note. The apply saves only how many operations had landed.
- A note recreated by Undo is a new note to sync. Links rewritten by a rename are not guaranteed to be restored exactly.

### OpenRouter and zero retention

- Every request carries the provider-routing preferences that restrict it to zero-retention endpoints, deny data collection and require the requested parameters. This holds whatever the account's own settings are.
- The model list comes from OpenRouter's public listing of zero-retention endpoints, filtered to endpoints that support tools and are not in the safety-retention tier, grouped into models. Release dates come from the public model list.
- Only open-weight models are listed: the public model list's `is_open_weight` must be true. On 2026-12-13 that kept 104 of the 172 zero-retention tool-capable models (the same set as a non-empty `hugging_face_id`). A saved or recent model that has left the list is simply not shown in it; the chat keeps using a saved one.
- The picker sorts by the Artificial Analysis indexes OpenRouter publishes under `benchmarks.artificial_analysis`, choosing the ones that fit an agent that reads, searches and edits notes: Intelligence (the default), Agentic (tool use) and Multilingual, plus Newest. Models with no score for the chosen index follow the scored ones, newest first. Coverage on 2026-12-13: intelligence 40 of 104, multilingual 25, agentic 0. The domain indexes (legal, finance and the like) and coding are not offered.
- Each row shows its scores compactly, "—" where there is none, and its parameter count when known.
- Parameter counts are not in OpenRouter's data. They come from the Hugging Face model API (`/api/models/{hugging_face_id}?expand[]=safetensors`, `safetensors.total`), looked up in Rust with the same bundled-TLS client, six at a time, after the list shows. They are cached in a file in the app's storage that the Rust side owns: a count is kept for good, a repo with no count is asked again after thirty days, a failed lookup is not cached. Sizes are shown only, never filtered on.
- The picker shows every open-weight model, with search and recently used models pinned first; there is no date filter.
- A refusal for lack of a zero-retention endpoint is shown as such and is never retried without the restriction.
- The streaming parser skips comment lines, treats an error delivered inside a successful response as a failure, and assembles tool-call arguments from fragments keyed by index.
- Cost is read from the usage the API returns.
- A conversation's total cost is the sum of its replies' costs, computed from the saved transcript, so it needs no new field and older files have one too. A reply that produced output but has no cost (no `cost` in its usage, or stopped before its usage came) marks the total partial.

### Chat screen

- Replies render with basic inline and block formatting. There are no tables. No existing read-only markdown view is reused, because none exists.
- `[[Note title]]` in a reply is resolved to a note and pushes it.
- Tool rows are collapsed by default and expand to the raw result.
- The header shows the current model and opens the picker.
- A reply cut off when the app is suspended is marked interrupted and offers Retry.

### Conversations

- Conversations are stored as files in the app's own storage, outside the vault. They hold the messages, tool calls and results, proposals with prior text, and usage. The key is never written there.
- There is a minimal conversation list and a New chat action.

### Settings

- The Experimental section holds: the feature toggle and caption, the OpenRouter key field with clear and replace, the system prompt editor with reset, and the speech model's download and delete controls.
- The key is stored in the Keychain, on this device only.
- The built-in system prompt gives the agent today's date, the folder tree, the rule that all changes go through one proposal per task, and the instruction to cite notes as wikilinks.

### Voice

- Dictation is available in the chat composer only.
- Tap starts recording and tap stops it. The transcript is inserted into the text field. Nothing is sent automatically and replies are not spoken.
- The engine is Parakeet v3 run through the FluidAudio library. This is the app's first third-party Swift package.
- Transcription happens when recording stops. There is no word-by-word display.
- The model is not bundled. The first mic tap states the size and asks to download it, shows progress, and works on any connection. The model is stored outside device backups.
- Audio is discarded after transcription.
- The app gains a microphone permission string. The privacy manifest is unchanged.

### Strings and docs

- The experimental screens use hardcoded English and are not added to the language catalogs. This passes the catalog audit, which does not scan Swift, but it is a deliberate exception to the localization convention; even debug-only buttons are translated today.
- The behavioral spec gets one page titled "Chat with notes (experimental)", tagged iOS, opening with a paragraph that states the gate. The hosted-sync page is the precedent for opening with the gate. The page is added with the merge request that makes the behavior true.

### Delivery

Three merge requests, each landing on main and reaching TestFlight on its own, all hidden behind the toggle:

1. The Rust agent crate and a Mac command-line runner.
2. The iOS side: the gate, Experimental settings, the chat screen, approvals, undo and the model picker.
3. Voice: the speech package, the model download and the mic button.

The Mac runner is a development tool in the agent crate. It runs the same loop, tools, apply and undo against a folder of notes, with approvals in the terminal. It is not part of the shipped `futo-notes` terminal client.

