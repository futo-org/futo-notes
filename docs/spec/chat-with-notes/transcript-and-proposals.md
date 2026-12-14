# Chat with notes — Transcript and proposals

Part of [Chat with notes (experimental)](../chat-with-notes.md).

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
  lines. A `fetch_page` row reads by its result instead: "Reading host…" while it
  runs, "Read host" when a page came back, "Stopped reading host" when the user
  stopped it, and "Could not read host" for an error. A web search has no row:
  the core never sees a search call. → `ChatToolRowLabelTests.swift`
  Expanded, it shows the raw result in selectable monospace text, or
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
  that changed since it read it. "Read" means the text `read_note` delivered:
  for a long note read in parts, the edit's find text must lie in a part it was
  given; a read past the end gives nothing; approving a rename or move does not
  count as reading the note. The proposal is refused back to the agent
  otherwise. A rename or move is refused at apply time if the note changed since
  it was proposed, like an edit or a delete. Links an earlier rename in the same
  proposal rewrote in it are the proposal's own change, not a change since:
  renaming or moving two notes where one links the other applies both. A note
  whose text before the apply was not the proposed text is refused even if that
  rewrite makes it match. Undo of a rename expects the text the move wrote (its
  own link to itself rewritten), not whatever a writer outside the app put there
  just after, so it never restores over such an edit.
- A create is made at exactly the proposed name, or refused if that name was
  taken meanwhile; it never becomes "title-2".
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
  skipped list. Undoing a rename or move puts the note back under its old name
  and restores exactly the notes whose links the rename rewrote; it rewrites no
  other link, so a link the user wrote to the new name stays. A rewritten note
  changed since is skipped, and so is every earlier change to a skipped note,
  even if its text matches an earlier state. A change whose own undo is refused
  holds back every note it touched the same way (a note a refused rename relinked
  is not deleted by the undo of its create). A skipped or held note is matched
  the way storage matches names, so `work/B` and `Work/B` are one note. Undo names each note by its exact
  id: a note whose name differs only in case is another note and is left alone.
  A step whose write landed but reported an error still has its undo, including a
  rename whose link to itself was rewritten.
- A proposal recovered after a crash has no Undo (see
  [conversations](conversations.md)).
- A rejected card reads "Rejected" with the reason when there was one.

> **Gap (iOS):** approved changes on an install that uses the real vault edit
> that vault and sync to the user's other devices. Deletes are permanent. Undo
> and the user's backups are the only safety net.
> A writer outside the app (the Files app, another app) that replaces a note in
> the instant between a guarded check and its write is not seen: applying and
> Undo share this race with the app's own sync writes.
