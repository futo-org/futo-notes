# Text-first editor: renderer handoff

For desktop (portable WASM under a text view), Android (Kotlin) and iPhone (Swift) renderer owners.
The shared Rust engine owns Markdown source, interpretation, editing, selection affinity and
in-session history; Store owns identity and debounced saves (no recovery log). Renderers hold display
text only and draw the engine's descriptions. AppState and sync are unchanged. The
[portable-core specs](../spec/editor/portable-core.md) are the behavioral authority; client notes
are in [editor engine adoption](editor-engine-adoption.md). Transport tests do not establish
renderer, IME, keyboard or device acceptance.

## 1. Host contract

Three layers, same semantics:

- **Portable (desktop):** `PortableSession` (`src/portable.rs`), exposed as `WasmSession`
  (`src/wasm.rs`, `src/wasm/`). The page applies each edit at once and returns it with an
  ordered `HostRequest` (`Append`, `Resume`); the host sends requests to a separate worker
  that owns the real Store (`crates/futo-notes-store/src/editor_session/portable.rs`) and
  answers with `HostAck`. The page never waits for an ack.
- **Native (Android/iPhone):** `NativeEditorSession` (`crates/futo-notes-ffi/src/editor/`),
  generated to Swift/Kotlin through UniFFI. It retains the opening Store for its lifetime
  and serializes calls on one attachment. `detach` checkpoints the Markdown before releasing.
- **Engine (Rust embedders, tests):** `EditorSession` and friends re-exported from
  `crates/futo-notes-editor/src/lib.rs`.

**Coordinates.** Source offsets are UTF-8 bytes and are not editing coordinates. Display
coordinates are UTF-8 bytes; the explicitly named UTF-16 entry points accept platform units.
Native input carries exact UTF-16 units (malformed included) with checked
fixed-width ranges, rejecting oversized values on 32-bit runtimes. Portable/WASM table and
find `*_utf16` variants take native units for input; FFI table, find, clipboard, completion
and link calls take byte ranges, so native hosts convert with `utf16_to_display`; results
stay byte ranges, converted with `display_to_utf16`. Reject surrogate splits. A replacement
addresses the old display; its returned selection addresses the new one. Ranges carry no
anchor/focus direction; the adapter owns direction and history policy.

**Revisions.** Every edit, selection, projection and find call names the revision it
addresses; a stale one returns `StaleRevision` and changes nothing. Apply returned
`ViewChange` values (semantic replacements, correspondence, selection, affinity) together, once.

**Correspondence.** A projection's `correspondence` is runs in display and source order that
tile both spaces: `{source, display, kind}`. `Literal` runs have equal lengths and map byte
for byte (offset arithmetic; adjacent literal stretches are one run); `Hidden` runs have an
empty display range (markers, hidden syntax); `Replaced` runs are one indivisible piece shown
as other text (such as a divider glyph) whose interior maps only to its whole source range,
even when lengths match. `Correspondence::source_bounds`/`display_at` do the mapping; where
pieces meet at one display offset, `source_at` chooses the caret.

**Request and reply semantics.** The portable page applies every edit to its own engine
and shows it at once; the returned `HostRequest` carries a session token and the next
monotonic sequence, and any number may be outstanding. A reply binds to exactly one request;
duplicate, old-incarnation and unknown replies change nothing. A successful reply advances
`accepted` and releases no view change (the page already shows the edit); an impossible
revision is `InvalidAcknowledgement`. An error reply pauses the page: input is refused
(`Paused`), while projection, queries and copy stay available, so the draft is always
copyable. `resume` asks the worker for its state; its reply returns the outstanding requests
the worker lacks, renumbered after the resume and in order. A failed engine call (stale
revision, invalid range) changes nothing and issues no request.

**Errors.** `HostAck.error` is `{kind, message}`: `kind` is `Deleted`, `StaleToken` or
`Rejected` (branch on it; `message` is for logs). Structured values: editor kinds (`StaleRevision`, `StaleClaim`, `InvalidText`,
`CompositionActive`, `ReplayMismatch`) and checkpoint mutations. A failed save does not pause input;
the draft stays copyable and the save retries.

**Ids and lifetimes.** Opening a session binds one note and vault guard. Rename/move
retargets the live session; a committed delete terminates it (late input, saves, resume
and cached requests cannot revive it). Image claims and find scans name their session
incarnation and go stale (`StaleClaim`, rejected scan) if the note is reopened. Stale attachments reject every call.

## 2. Threading and lifetime guide

- **Store and FFI calls block.** Native: call on the I/O worker, never the UI thread.
  Desktop: the Store worker does all filesystem I/O.
- **Display first, stream requests.** The page applies the edit and shows it at once, then
  sends its request to the worker without waiting; the worker replays requests in sequence
  order and takes only the attachment lock, so a save or rename on the worker never delays
  typing. Send requests in order.
- **Save scheduling.** An edit sets the 500 ms idle and 2 s max-wait deadlines before the
  engine applies. Schedule with `save_delay()` (optional Store-clock duration:
  none = nothing pending, zero = due); never compare a raw deadline to a platform clock.
- **Find scans** run anywhere: take `find_scan_request` after input settles (carries
  incarnation, revision, generation, text, soft breaks, table `barriers`), run `FindScanRequest.run()`
  in Rust, native `editor_find_scan`, or WASM `find_scan` on any worker/thread, then
  `find_apply_scan` on the session
  thread. A result for another session incarnation, revision or query generation, or after
  close, is rejected with no state change. Typing never triggers a scan.
- **Note ids.** The Store delivers vault ids to a live session on open (call
  `refresh_note_ids` only on later vault changes); delivery never
  changes source, selection, history or a composition.
- **Composition conventions:**

  | Command                      | While composing                   |
  | ---------------------------- | --------------------------------- |
  | `paste_markdown`, tag edits  | staged until the composition ends |
  | `table_key`, `table_command` | `CompositionActive`               |
  | `find_step`                  | no-op                             |

- **Sessions are single-owner.** Native calls serialize through the attachment lock; do
  not share a portable session across threads.

Desktop transport: [text-first-editor-desktop-host.md](text-first-editor-desktop-host.md).

## 3. Compatibility

- No recovery log: nothing writes or reads `.futo-editor-recovery` (dropped 2026-11-02, ADR-0012).
- WASM test builds enable `test-clock` (`scripts/test-editor-wasm.mjs`); never ship with it.
- Renderers own the caret, selection direction/history policy, IME adapter, atoms (wikilink labels,
  images, dividers), find UI, completion menu and copyable-failure UI; the engine supplies data.
