# Chat with notes (experimental) *(iOS)*

An experiment, offered only on installs that can reach it: a Debug build
(`FUTO_DEBUG_BUILD`), an install signed for development or ad hoc (it carries
`embedded.mobileprovision`; App Store and TestFlight re-signing removes the
file), or an install whose `AppTransaction` reports the sandbox environment,
which is how TestFlight reports. When the channel cannot be determined
(production, Xcode StoreKit testing, an unverified transaction, an error,
offline) the whole feature is absent: no Settings section, no list button. It is
also off until the user turns it on in Settings. Nothing here exists on desktop
or Android. → `ChatGate.swift`

> **Gap (iOS):** the sandbox check can also match an App Review install, so a
> reviewer may see the Experimental section. It is accepted for the experiment
> and recorded as unverified: the environment value cannot be observed locally.

All text on these screens is hardcoded English. They have no catalog keys and are
not localized. `audit:languages` reads only `languages/*.json`, so it does not
see them. → [localization.md](localization.md)

## Settings: Experimental

- Settings has an **Experimental** section, above Danger zone, shown only when
  the gate allows. → `ExperimentalSettingsSection.swift`
- A **Chat with notes** toggle, off by default, with the caption "Notes the
  agent reads are sent to OpenRouter with your key." Stored in
  `futo.experimental.chatEnabled`.
- With no key saved the section shows an **OpenRouter key** secure field and a
  Save button that stays disabled while the field is blank.
- With a key saved the section shows "Key saved (…" plus its last four
  characters, a **Replace** button that shows the field again, and a **Clear**
  button.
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

## What the agent does

- One OpenRouter chat-completions loop over the local notes, with four tools:
  `search_notes` (keyword, not semantic), `list_notes` (folders, and the notes in
  one folder, newest first), `read_note` (full text by id, in parts when long) and
  `propose_changes` (the only write tool). → `crates/futo-notes-agent`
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
- The model list is the models with a tool-capable zero-retention endpoint.
- The system message is the custom prompt or the default, then today's date and
  the folder list.
- A run stops after 50 model calls with a "Paused after N model calls" row and a
  Continue button.
- The notes the agent reads are sent to OpenRouter. Nothing is sent before the
  first message.

## Transcript

- A reply streams in. Its text renders as simple Markdown (code fences,
  `#`/`##`/`###` headings, bullet and numbered lists, bold, italic, code, links,
  strikethrough), with no tables and no WebKit. → `ChatMarkdownText.swift`
- `[[target]]` and `[[target|alias]]` in a reply become tappable links. The
  spans, targets and labels come from Rust (`chat_reply_links`): the target is
  the text before the first `|` exactly as written, and the label is the alias,
  or else the target's last path component, shown as literal text. A tap
  resolves the target with the Rust note rule and opens the note. When nothing
  matches, an alert reads "No note matches [[target]]".
- Reasoning shows as a collapsed **Reasoning** group, only when non-empty.
- Each tool call is a collapsed row reading `name(args)` in monospace, at most two
  lines. Expanded, it shows the raw result in selectable monospace text, or
  "Running…".
- A reply's footer reads "model · 1,234 in · 56 out (12 reasoning) · $0.0012 ·
  3.4 s", with the finish reason added when it is not `stop` or `tool_calls`.
- A reply ends Stopped, Interrupted or Failed with that word under it.
- A failure shows a plain line for its kind (key not accepted, out of credits,
  no zero-retention provider, context full, rate limited, provider failed,
  network, unexpected reply), the HTTP status and the raw detail in selectable
  monospace text.
- **Retry** appears only on the last row, and only when that row is an Interrupted
  reply or a failure, and only while no run is in flight. It resumes the run.
  **Continue** on the paused row does the same.
- Stop ends the run at once and marks the reply Stopped. A proposal still waiting
  is dismissed.

## Proposals

- A change is never made until the user approves the whole proposal. The card is
  titled "Proposed changes", shows the summary, then one entry per operation.
  → `ProposalCard.swift`
- Create shows "Create **title** in folder" and the full text. Edit shows
  "Edit **title**" and a line diff with two lines of context (added lines green
  with "+ ", removed red with "− ", a gap as "⋯"). Delete is in the danger colour.
  Rename shows "old → new". Move shows "folder → new folder".
- The agent may only edit a note it has read in this conversation, and not one
  that changed since it read it. "Read" means the text `read_note` delivered:
  for a long note read in parts, the edit's find text must lie in a part it was
  given; a read past the end gives nothing; approving a rename or move does not
  count as reading the note. The proposal is refused back to the agent
  otherwise. A rename or move is refused at apply time if the note changed since
  it was proposed, like an edit or a delete.
- A create is made at exactly the proposed name, or refused if that name was
  taken meanwhile; it never becomes "title-2".
- A pending card has **Approve all** and **Reject**. Reject reveals an optional
  reason and **Send rejection**, which gives the agent the reason.
- Before approving, the app waits up to five seconds for note editors to finish
  saving. If one has not, "A note is still saving. Try again in a moment." shows
  and nothing is applied.
- Applying runs through the store's guarded write, then the open note list and any
  open editor pick the change up. A card then reads "Applied", or "Applied 3 of 5
  — failed: reason". An applied card has **Undo**.
- Undo restores what the proposal changed, skips any note changed since, and adds a
  notice "Undone: …; skipped: … (changed since)". The card reads "Undone" with a
  skipped list. Undoing a rename or move puts the note back under its old name
  and restores exactly the notes whose links the rename rewrote; it rewrites no
  other link, so a link the user wrote to the new name stays. A rewritten note
  changed since is skipped. A step whose write landed but reported an error
  still has its undo.
- A rejected card reads "Rejected" with the reason when there was one.

> **Gap (iOS):** approved changes on an install that uses the real vault edit
> that vault and sync to the user's other devices. Deletes are permanent. Undo
> and the user's backups are the only safety net.

## Conversations

- Each conversation is one file, `Application Support/chat/<id>.json` (under UI
  tests, `Application Support/ui-tests/<run>/chat/`), outside the vault and
  outside Documents. The content is exactly what the Rust core exports; Swift
  never parses it, and the key is never in it. → `ConversationFiles.swift`
- The state is saved after a send, a finished run, a failure, a pause, a proposal
  awaiting approval or applied, an undo, when the app goes to the background and
  when the conversation closes. An empty chat writes no file.
- An approved proposal changes no note until the conversation has been saved as
  applying. The core asks for that save on its own thread, so it does not depend
  on the chat screen still being open. If the save fails (a full disk, a deleted
  conversation), no note changes: a failure row gives the reason and the card
  still waits for Approve or Reject. → `ChatEventFunnel.swift`
- Reopening a conversation saved while a proposal was applying (the app was
  killed or crashed mid-apply) checks each operation against the vault by exact
  text, in one consistent read, and nothing is applied again. Operations that
  landed read as applied and keep **Undo**: the card reads "Applied", or
  "Applied 1 of 3 — failed: applying was cut off. Not applied: …", and a notice
  lists what was applied. A rename counts as landed only when its old name is
  gone and the new one holds the note's own text. A note that holds neither the
  approved text nor the proposal's is listed as "Changed since, not undoable"
  and Undo leaves it. A note that cannot be read, or an operation that looks
  landed after one that plainly did not (the apply stops at its first refusal,
  so a match there is somebody else's note), is listed as "Could not tell
  whether these were applied, not undoable". If nothing had landed, the card
  waits for approval again. The settled conversation is saved straight away.

> **Gap (iOS):** after a crash, undoing a recovered rename restores the links it
> rewrote only in notes the same proposal created or edited; links it rewrote in
> other notes keep the new name, and the notice says so. Progress is not saved
> per operation, so a create whose exact text appeared meanwhile at its name,
> with nothing before it in the proposal, is still read as landed.
- Launch reopens the last conversation (`futo.experimental.chatConversation`). A
  file the core refuses (a newer version, a corrupt file) opens as a new chat.
- **Conversations** is a sheet listing saved chats, newest first, each with its
  title and last-updated time. Tapping a row opens it. A swipe deletes it. **New
  chat** starts one. **Done** closes the sheet.
- Deleting the open conversation starts a new one and cannot be written back by a
  late event.
- Full reset (Settings → Danger zone) deletes every conversation and the saved
  key, and drops the open one.

## Backgrounding

- When the app goes to the background during a run, it asks the system for time
  to finish. This is app-wide, so a run keeps it even after the chat screen is
  popped.
- If the time runs out, the run ends as Interrupted: the reply is marked
  Interrupted with Retry, and a run cut off between replies (in a tool batch, or
  while a proposal applied) gets an empty Interrupted reply to carry the Retry.
  The core records that reply in the conversation, so the saved file reopens
  the same way; so does a file saved mid-run or mid-apply by an app that was
  killed.
- Coming back to the foreground ends the wait.

## Model picker

- A sheet listing models: name, id, the date listed, context in thousands and
  dollars per million tokens in and out. The chosen model has a check. Choosing
  one stores it and its context length, and closes the sheet.
- A failed list shows the raw detail and **Retry**.
- By default only models listed in the last 183 days show, newest first, and
  **Show all models** removes that limit.
- The search field matches name or id, ignoring case. While it is non-empty it
  looks through every model, so an old model is still found.
- A **Recent** section above the rest holds up to five previously chosen models,
  newest first, even when they are older than six months.
- A model whose expiry date has passed is hidden.
- The list is fetched once per app session.

> **Gap (iOS):** a model is added to Recent when chosen in the sheet, not when a
> message is sent with it. A model chosen in an earlier session and sent with
> since stays where it was.

## Voice input

- The composer has a **mic** button, to the right of the field. It dictates into
  the chat composer only; no other text field has one. → `Voice/MicButton.swift`
- Tap to start recording, tap again to stop. The button is a mic at rest, a red
  stop circle while recording, a spinner while transcribing and a slashed mic
  after an error, which an alert explains. Speech is turned into text on the
  device with NVIDIA Parakeet TDT 0.6B v3 through FluidAudio; no audio or text
  is sent anywhere for it. → `Voice/SpeechEngine.swift`
- The transcript goes at the end of the draft, after a space when the draft does
  not already end in whitespace. It is never sent: the user reads it, edits it
  and presses send. Leaving the screen, backgrounding the app or a call
  interrupting abandons a recording in progress.
- The first time the microphone is used iOS asks for permission, with the
  `NSMicrophoneUsageDescription` text, which is localized in the six catalogs.
  If it is refused the error says Microphone access is off and points at Settings.
- The speech model is not bundled. With no model, tapping the mic asks
  "Download the speech model (about 480 MB)?" with Download and Cancel. While it
  downloads the button shows a progress circle, or a spinner while compiling,
  and the screen stays awake. → `Voice/SpeechModelStore.swift`
- The audio is recorded to a temporary file, 16 kHz mono, and the file is
  deleted when transcription ends, fails, or is cancelled, and at the next
  launch if the app was killed mid-recording. No audio is kept. → `Voice/VoiceRecorder.swift`
- The loaded model is released when the screen goes away, the app is
  backgrounded or the system warns about memory, and loads again on the next use.
- The model lives in `Application Support/speech/`, which is excluded from
  backups. In Settings, under Experimental, a **Speech model** row reads Not
  downloaded, Downloading 42%, Download failed, or Ready (with its size on disk),
  with **Download (about 480 MB)** or **Delete speech model**. Delete removes the
  files at once, with no confirmation, and is also offered after a failed or
  interrupted download that left files behind. → `Voice/SpeechModelRows.swift`
- A footnote reads "Speech recognition: NVIDIA Parakeet TDT 0.6B v3 (CC BY 4.0)
  via FluidAudio (Apache-2.0)".

> **Gap (iOS):** recorded as unverified when this was written: dictation from a
> real microphone on a physical device, and its memory use and time there. The
> model download, compile, delete and transcription of a synthesised file were
> checked on a simulator.

## Puppet verbs *(debug builds)*

- Root list: `OpenChat`, refused with a 409 naming `SetChatEnabled` while the
  button is hidden. On the chat screen only `GoBack` is a shell verb.
- Chat screen: `SendChatMessage {text}`, `StopChat`, `RetryChat`, `UndoProposal
  {id}`, `NewChat`, `OpenConversations`, `OpenModelPicker`. Each is offered only
  when its control could be tapped. The mic adds `StartDictation` (refused with
  a 409 naming `DownloadSpeechModel` while the model is missing) or, while
  recording, `StopDictation`. A pending card adds `ApproveProposal` and
  `RejectProposal {reason?}`.
- Model picker: `ChooseChatModel {id}`, `SetShowAllModels {enabled}`,
  `RetryModels`, `DismissDialog`. Conversation list: `OpenConversation {id}`,
  `NewChat`, `DismissDialog`.
- Settings: `SetChatEnabled {enabled}`, `DownloadSpeechModel` and
  `DeleteSpeechModel`, each offered only while its row's button is. There is no
  verb for the key, so a key never reaches a puppet log.

## FFI exports *(proposed exception, unconfirmed)*

- The chat exports in `futo-notes-ffi` (`ChatSession`, `chat_models`,
  `chat_conversation_summary`, `chat_reply_links` and their types) exist for this experiment alone.
  They are experimental and may be removed when the experiment ends.
- This is **proposed**, and the maintainer has not confirmed it. It departs from
  the usual shape, where a capability ships on both phones and an export stays.
  Android gets the generated bindings and no screen.
