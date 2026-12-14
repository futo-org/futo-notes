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
  killed or crashed mid-apply) infers nothing from the notes, and nothing is
  applied again. The card reads "Applying was cut off. Undo is not available."
  and lists every operation as "Applied", "Not applied" or "Could not tell", and
  a notice says the same. Operations the saved count covers are applied. The one
  in progress is "Not applied" only if it is a create, edit or delete whose one
  note plainly shows it never ran in one consistent read (the note still holds
  the approved text, or a create's name is still free); a rename or move in
  progress may already have rewritten backlinks, so it is always "Could not
  tell", as is anything else. Those after it were never attempted. A file saved
  without the count lists every operation as "Could not tell". Once applying
  began the card never waits for approval again, even if nothing landed. The
  settled conversation is saved straight away, and the agent reads the notes
  those operations name again before changing them.
- A recovered proposal offers no Undo. Undo's only guard is exact text, and
  after a crash text cannot prove a note is still only the agent's: while the app
  was down another device or the user may have put back an earlier text, written
  the same one, or replaced a note with one whose name differs only in case.
  Every such case found let Undo overwrite or delete somebody else's note, so the
  user undoes by hand, from the card's list.
- Launch reopens the last conversation (`futo.experimental.chatConversation`). A
  file the core refuses (a newer version, a corrupt file) opens as a new chat.
  A saved conversation opens off the main thread (settling an interrupted apply
  reads the vault and can wait behind sync); the chat screen shows a spinner
  until it is open. One deleted, or wiped by Full reset, while it opened is
  dropped, not written back, and so is one opened before a later choice (New
  chat, another conversation) that it would otherwise replace.
- **Conversations** is a sheet listing saved chats, newest first, each with its
  title and last-updated time, followed by its total cost as the chat header
  shows it ("· $0.0123", "· $0.0123 (partial)") once a reply has finished.
  Tapping a row opens it. A swipe deletes it. **New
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
  file or recording cannot be deleted, the folder holding recordings cannot be
  listed, or the Keychain refuses to delete the key, the rest is still cleared
  and the reset reports failure.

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

- A sheet listing every open-weight model: name, id, the date listed, context in
  thousands and dollars per million tokens in and out, then a line
  "27.8B · Intel 47 · Agentic — · Multi 63": the parameter count when known, and
  the Artificial Analysis intelligence, agentic and multilingual indexes, "—"
  where OpenRouter has none. The agentic index is left out of the line while no
  listed model has one ("Intel 47 · Multi 63"). The chosen model has a check. Choosing one stores it
  and its context length, and closes the sheet.
- A failed list shows the raw detail and **Retry**.
- A segmented **Intelligence / Agentic / Multilingual / Newest** control sorts the
  list, Intelligence until another is chosen; the choice is remembered. A score
  sort puts the highest first and the models with no score after, newest first.
  The footer names the source of the scores. **Agentic** is offered only while
  some listed model has an agentic score (none of 104 on 2026-12-13) and comes
  back by itself once one does; while it is hidden, a remembered Agentic choice
  sorts by Intelligence, and is kept. → `sort_models`, `ChatFormatting.swift`
  `ChatModelText.shownSort`
- Parameter counts come from Hugging Face (`safetensors.total` of the model's
  `hugging_face_id`) and fill in after the list shows; a model whose count
  cannot be had shows none. They are cached in `Application
  Support/chat-model-sizes.json`: a count is kept for good, a repo with no count
  is asked again after thirty days, a failed lookup the next app session. At most
  six lookups run at once. There is no filtering by size. → `model_sizes.rs`
- The search field matches name or id, ignoring case.
- A **Recent** section above the rest holds up to five previously chosen models,
  newest first. A recent model that is no longer listed is left out.
- A model whose expiry date has passed is hidden.
- The list is fetched once per app session.

> **Gap (iOS):** a model is added to Recent when chosen in the sheet, not when a
> message is sent with it. A model chosen in an earlier session and sent with
> since stays where it was.
