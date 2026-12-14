# Chat with notes (experimental) *(iOS)*

An experiment, offered only to debug and TestFlight builds. Two locks, both
needed. First, a compile condition, `FUTO_CHAT`: on for Debug and for the
TestFlight dogfood archives (the default branch and prerelease tags), empty for a
stable `vX.Y.Z` archive, the one App Review and the App Store get
(`apps/ios/project.yml`, `ci/cirrus/ios-build.yml`). Without it the Experimental
section, the list button, the chat screen's route, the puppet's `OpenChat`, the
dictation code and the microphone usage string are not in the build. Second, a
release build that has it must also be a TestFlight install:
`AppDistributor.current` must answer `testFlight`. Any other answer (App Store,
which App Review runs, a marketplace, `other` for development, ad hoc, enterprise
or re-signed installs) or an error hides the whole feature: no Settings section,
no list button. A stable release candidate installed from TestFlight therefore
has no chat; that is accepted. Chat is also off until the user turns it on in
Settings. Nothing here exists on desktop or Android. → `ChatGate.swift`

> **Gap (iOS):** the TestFlight-versus-App Store answer can only be seen on a real
> TestFlight install and a real App Store install; locally only the verdict for
> each answer is tested (`ChatGateTests`). The chat Swift types other than the
> entry points (the chat screen's model, the Settings section's view) and the
> Rust agent are still linked into a stable build, unreachable.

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

## What the agent does

- One OpenRouter chat-completions loop over the local notes, with four tools:
  `search_notes` (keyword, not semantic), `list_notes` (folders, and the notes in
  one folder, newest first), `read_note` (full text by id, in parts when long) and
  `propose_changes` (the only write tool). → `crates/futo-notes-agent`
- Every request asks for zero data retention (`zdr`, `data_collection: deny`,
  `require_parameters`) and is never retried without it.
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
  **Continue** on the latest paused row does the same, for as long as the session
  is paused, even after an Undo notice below it.
- Stop ends the run at once and marks the reply Stopped. A proposal still waiting
  is dismissed.

## Proposals

- A change is never made until the user approves the whole proposal. The card is
  titled "Proposed changes", shows the summary, then one entry per operation.
  → `ProposalCard.swift`
- Every operation names its folder ("the top level" for none), so two notes
  with the same title cannot be confused. Create shows "Create **title** in
  folder" and the full text. Edit shows "Edit **title** in folder" and a line diff
  with two lines of context (added lines green with "+ ", removed red with "− ", a
  gap as "⋯"). Delete shows "Delete **title** in folder" in the danger colour and
  the full text being deleted. Rename shows "Rename **old** → **new** in folder".
  Move shows "folder → new folder".
- The agent may only edit a note it has read in this conversation, and not one
  that changed since it read it. The proposal is refused back to the agent
  otherwise.
- A pending card has **Approve all**, **Reject** and **Dismiss**. Reject reveals
  an optional reason and **Send rejection**, which gives the agent the reason.
  Dismiss ends the run and marks the card Dismissed, as Stop does.
- Before approving, the app waits up to five seconds for note editors to finish
  saving. If one has not, "A note is still saving. Try again in a moment." shows
  and nothing is applied.
- Applying runs through the store's guarded write, then the note list and any
  open editor pick the change up through the same path a sync cycle's writes take
  (an open editor follows a rename), and sync is told, as after a hand edit. A card then reads "Applied", or "Applied 3 of 5
  — failed: reason". An applied card has **Undo**.
- Undo restores what the proposal changed, skips any note changed since, and adds a
  notice "Undone: …; skipped: … (changed since)". The card reads "Undone" with a
  skipped list.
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
  on the chat screen still being open. → `ChatEventFunnel.swift`
- Reopening a conversation saved while a proposal was applying (the app was
  killed or crashed mid-apply) checks each operation against the vault by exact
  text, and nothing is applied again. Operations that landed read as applied and
  keep **Undo**: the card reads "Applied", or "Applied 1 of 3 — failed: applying
  was cut off. Not applied: …", and a notice lists what was applied. A note that
  holds neither the approved text nor the proposal's is listed as "Changed since,
  not undoable" and Undo leaves it. If nothing had landed, the card waits for
  approval again. The settled conversation is saved straight away.
- Launch reopens the last conversation (`futo.experimental.chatConversation`). A
  file the core refuses (a newer version, a corrupt file) opens as a new chat.
- **Conversations** is a sheet listing saved chats, newest first, each with its
  title and last-updated time. Tapping a row opens it. A swipe deletes it. **New
  chat** starts one. **Done** closes the sheet.
- Each conversation has one writer. Leaving a conversation stops a streaming
  reply but keeps a proposal awaiting approval and a pause as they were. While an
  apply, undo or run of a conversation that was left is still going, reopening it
  returns to that same conversation rather than opening it a second time.
- Deleting a conversation, open or not, means a late event from it cannot write it
  back; deleting the open one starts a new one.
- Full reset (Settings → Danger zone) first stops chat: no approve, undo or send
  is accepted, streaming replies stop, and an apply or undo already changing notes
  is waited for (up to 30 seconds; if it has not finished, the reset fails and
  nothing is wiped). An approve or undo that was waiting for editors is refused
  if a reset began meanwhile. Then the vault is reset, and every conversation,
  the saved key and any dictation audio are deleted. If the Keychain refuses to
  delete the key the reset reports failure.

## Backgrounding

- When the app goes to the background during a run, it asks the system for time
  to finish. This is app-wide, so a run keeps it even after the chat screen is
  popped.
- If the time runs out, the run ends as Interrupted: the reply is marked
  Interrupted with Retry, and a run cut off between replies gets an empty
  Interrupted reply to carry the Retry. The saved file reopens the same way.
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
  Only a build with chat has the key or its translations.
  If it is refused the error says Microphone access is off and points at Settings.
- The speech model is not bundled. With no model, tapping the mic asks
  "Download the speech model (about 480 MB)?" with Download and Cancel. While it
  downloads the button shows a progress circle, or a spinner while compiling,
  and the screen stays awake. → `Voice/SpeechModelStore.swift`
- The audio is recorded to a temporary file, 16 kHz mono, and the file is
  deleted when transcription ends, fails, or is cancelled. Every launch deletes
  any recording a killed app left behind, in every build and whether or not chat
  is offered, and so does Full reset. No audio is kept.
  → `Voice/VoiceRecorder.swift`, `ChatDictationFiles.swift`
- A transcript belongs to the conversation it was dictated in: if the chat
  switches to another conversation first, it is dropped.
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
  recording, `StopDictation`. A pending card adds `ApproveProposal`,
  `RejectProposal {reason?}` and `DismissProposal`.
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
