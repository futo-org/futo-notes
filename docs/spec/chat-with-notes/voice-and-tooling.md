# Chat with notes — Voice input, puppet verbs and FFI exports

Part of [Chat with notes (experimental)](../chat-with-notes.md).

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
- Model picker: `ChooseChatModel {id}`, `SetModelSort {sort}` (`intelligence`,
  `agentic`, `multilingual` or `newest`, `agentic` only while the control offers
  it; it returns the first five ids),
  `RetryModels`, `DismissDialog`. Conversation list: `OpenConversation {id}`,
  `NewChat`, `DismissDialog`.
- Settings: `SetChatEnabled {enabled}`, `DownloadSpeechModel` and
  `DeleteSpeechModel`, each offered only while its row's button is. There is no
  verb for the key, so a key never reaches a puppet log.

## FFI exports *(proposed exception, unconfirmed)*

- The chat exports in `futo-notes-ffi` (`ChatSession`, `chat_models`,
  `chat_sort_models`, `chat_cached_model_sizes`, `chat_fetch_model_sizes`,
  `chat_conversation_summary`, `chat_reply_links` and their types) exist for this
  experiment alone.
  They are experimental and may be removed when the experiment ends.
- This is **proposed**, and the maintainer has not confirmed it. It departs from
  the usual shape, where a capability ships on both phones and an export stays.
  Android gets the generated bindings and no screen.
