# Chat with notes — Conversations, backgrounding and the model picker

Part of [Chat with notes (experimental)](../chat-with-notes.md).

## Conversations

- Each conversation is one file, `Application Support/chat/<id>.json` (under UI
  tests, `Application Support/ui-tests/<run>/chat/`), outside the vault and
  outside Documents. The content is exactly what the Rust core exports; Swift
  never parses it, and the key is never in it. → `ConversationFiles.swift`
- The state is saved after a send, a finished run, a failure, a pause, a proposal
  awaiting approval or applied, an undo, when the app goes to the background and
  when the conversation closes. An empty chat writes no file.
- An approved proposal changes no note until the conversation has been saved as
  applying, and it is saved again after each operation lands, with how many had.
  The core asks for these saves on its own thread, so they do not depend on the
  chat screen still being open. If the first save fails (a full disk, a deleted
  conversation), no note changes: a failure row gives the reason and the card
  still waits for Approve or Reject. If a later one fails, the apply stops there:
  "Applied 1 of 3 — failed: …" with the reason, and what landed keeps Undo; a
  failure after the last operation reads "Applied 3 of 3 — failed: …" and the
  run ends. Any other save of the conversation while it applies (going to the
  background, closing it) carries the count too, and is written in turn with the
  apply's own saves, so it never replaces a newer count.
  → `ChatEventFunnel.swift`
- Reopening a conversation saved while a proposal was applying (the app was
  killed or crashed mid-apply) checks each operation against the vault by exact
  text, in one consistent read, and nothing is applied again. Operations that
  landed read as applied and keep **Undo**: the card reads "Applied", or
  "Applied 1 of 3 — failed: applying was cut off. Not applied: …", and a notice
  lists what was applied. A rename counts as landed only when its old name is
  gone and the new one holds the note's own text. A note that holds neither the
  approved text nor the proposal's is listed as "Changed since, not undoable"
  and Undo leaves it. Operations the saved count says had landed are applied;
  those after the one in progress were never attempted. For the one in
  progress, a missing note for a delete or a note matching a create proves
  nothing (another device may have done it). That operation, a note that
  cannot be read, and, in a file saved without the count, an operation that
  looks landed after one that plainly did not, are listed as "Could not tell
  whether these were applied, not undoable". If nothing had landed, the card
  waits for approval again. The settled conversation is saved straight away.

> **Gap (iOS):** after a crash, undoing a recovered rename restores the links it
> rewrote only in notes the same proposal created or edited; links it rewrote in
> other notes keep the new name, and the notice says so.
- Launch reopens the last conversation (`futo.experimental.chatConversation`). A
  file the core refuses (a newer version, a corrupt file) opens as a new chat.
  A saved conversation opens off the main thread (settling an interrupted apply
  reads the vault and can wait behind sync); the chat screen shows a spinner
  until it is open. One deleted, or wiped by Full reset, while it opened is
  dropped, not written back, and so is one opened before a later choice (New
  chat, another conversation) that it would otherwise replace.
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
  if a reset began meanwhile. Each conversation is saved as it is closed. Then
  the vault is reset, and every conversation, the saved key and any dictation
  audio are deleted, and every chat preference (the switch, the model, the
  custom system prompt, the recent models, the last conversation) is cleared; a
  vault reset that fails leaves every conversation as saved. If a conversation
  file or recording cannot be deleted, or the Keychain refuses to delete the
  key, the rest is still cleared and the reset reports failure.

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
