# Chat with notes — Settings, the list button and what the agent does

Part of [Chat with notes (experimental)](../chat-with-notes.md).

## Settings: Experimental

- Settings has an **Experimental** section, above Danger zone, shown only when
  the gate allows. → `ExperimentalSettingsSection.swift`
- A **Chat with notes** toggle, off by default, with the caption "Notes the
  agent reads are sent to OpenRouter with your key. Web searches go through
  OpenRouter to Exa, which keeps them under its own policy: zero-retention
  routing does not cover them, and each search costs $0.007. Pages the agent
  opens load straight from this device, so those sites see your IP address,
  and what the agent reads from them is sent to OpenRouter like notes."
  Stored in `futo.experimental.chatEnabled`. The caption is the whole
  disclosure: there is no consent step, so someone who turned chat on before
  the web tools existed is not asked again and finds the web part here.
- With no key saved the section shows an **OpenRouter key** secure field and a
  Save button that stays disabled while the field is blank.
- With a key saved the section shows "Key saved (…" plus its last four
  characters, a **Replace** button that shows the field again, and a **Clear**
  button. Replacing a key updates the Keychain item in place, so the old key
  stays until the new one is saved. A save or clear the Keychain refuses shows
  its error under the section, and a failed clear keeps showing the saved key.
- The key lives in one Keychain item: service `com.futo.notes.chat`
  (`com.futo.notes.dev.chat` in a Debug build), account `openRouterKey`,
  `WhenUnlockedThisDeviceOnly`, never synchronizable. It does not leave the device
  and is in no log, conversation file or puppet reply. → `ChatKeychain.swift`
- A **System prompt** editor shows the default prompt until the user changes it.
  Every edit is saved at once. Text equal to the default, or blank, is stored as
  empty, which means "use the default".
- **Reset to default** restores the default text and is disabled while the
  editor already shows it.

> **Gap (iOS):** clearing the editor completely stores empty (the default applies
> at send time) but leaves the editor blank until the section next appears, when
> it shows the default again.

## The list button and the screen

- When the gate allows and the toggle is on, the root list's nav bar has a
  **Chat with notes** button (`bubble.left.and.text.bubble.right`,
  `accessibilityIdentifier` `nav-chat`) that pushes `Route.chat`. The chat is
  pushed only from there, so its stack is `[.chat]`. → `NoteListView.swift`
- A note cited in a reply pushes `.note(id)` on top of the chat. Back returns to
  the chat with the conversation intact.
- Folding or unfolding the device drops `.chat` from the path the pages shell
  gets. The conversation survives in `ChatHub`.
- `ChatHub` owns the open conversation. Popping and pushing the chat again
  returns to the same one. → `ChatHub.swift`
- The header's centre is a button naming the chosen model, or "Choose model".
  It opens the model picker.
- The trailing toolbar has **Conversations** (`list.bullet`) and **New chat**
  (`square.and.pencil`).
- With no key saved a banner replaces the composer: "Add your OpenRouter key in
  Settings → Experimental". Tapping it opens Settings.
- With no model chosen the banner reads "Choose a model" and opens the picker.
- The composer is a one-to-six-line field, "Ask about your notes", with a Send
  button, disabled while the text is blank. While a run is in flight the
  button is Stop.
- A context meter pinned to the top shows "12k / 128k tokens" with a progress
  bar: the last call's prompt plus completion tokens against the chosen model's
  context length. It is hidden while either number is unknown. → `ChatContextMeter`
- The same strip shows the conversation's total cost at its right, "Total
  $0.0123": the sum of every finished reply's cost. When a reply produced output
  but has no cost (its usage had none, or it was stopped before usage came) it
  reads "Total $0.0123 (partial)", and "Total Cost unknown" when no reply has a
  cost. Before any reply finishes there is no total. The total is worked out from
  the saved replies, so a conversation saved before totals existed has one too.
  → `conversation_cost`, `ChatCostText`

## What the agent does

- One OpenRouter chat-completions loop over the local notes, with four tools:
  `search_notes` (keyword, not semantic), `list_notes` (folders, and the notes in
  one folder, newest first), `read_note` (full text by id, in parts when long) and
  `propose_changes` (the only write tool). → `crates/futo-notes-agent`
- Two web tools are always offered: OpenRouter's web search (Exa) and
  `fetch_page` (see [Web search and pages](web-search.md)).
- Every request asks for zero data retention (`zdr`, `data_collection: deny`,
  `require_parameters`) and is never retried without it. Before a model call the
  core reads OpenRouter's zero-retention endpoint list (kept ten minutes) and
  names the model's tool-capable endpoints without Safety Retention in
  `provider.only`, and its Safety Retention endpoints in `provider.ignore`, so
  the account's Safety Retention setting cannot widen the routing. A model with
  no such endpoint gets no request: the run fails as "no zero-retention
  provider".
- A Debug build may point the chat at a local stand-in (`FUTO_CHAT_BASE_URL`,
  loopback `http` only). The stand-in gets a made-up key, never the saved one;
  any other URL is ignored.
- The model list is the open-weight models (`is_open_weight`) with a tool-capable
  zero-retention endpoint.
- The system message is the custom prompt or the default, then today's date and
  the folder list.
- A run stops after 50 model calls with a "Paused after N model calls" row and a
  Continue button.
- The notes the agent reads are sent to OpenRouter. Nothing is sent before the
  first message.
