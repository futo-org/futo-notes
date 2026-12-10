## Further Notes

### Not yet verified

- **Channel check.** The mechanism for telling a TestFlight install from an App Store install has not been chosen or tried. The app has no such check today.
- **FluidAudio fit.** It has not been confirmed that FluidAudio builds against the app's iOS 18 minimum and current toolchain. If it does not, the choice of speech engine goes back to Justin before anything is swapped.
- **Speech model size and accuracy.** The 480 MB figure and the accuracy claims are the vendor's. Memory use and speed on a phone were not found anywhere and need measuring.
- **Zero-retention refusal.** OpenRouter does not document the status or message. Handle 403, 404 and 503 until a live request shows which it is.
- **Tool-call streaming shape.** Assumed to follow the OpenAI format. Not confirmed from OpenRouter's documentation.
- **Open note beside the chat.** How an open editor reacts to an agent write was inferred from code, not run. The phone layout avoids the case; it must be tested before the foldable layout or an editor entry point is added.

### Accepted risks

- **Deletes are permanent.** The engine unlinks the file. There is no trash, and sync removes the note from every device. The safeguards are the approval card, Undo, and Justin's own backup.
- **App Review.** The App Store binary carries a microphone permission string, a speech library and OpenRouter code that no store user can reach. A reviewer may ask where the microphone is used. The answer is a review note; the fallback is the hosted-sync style compile condition, at the cost of hiding the feature on release-candidate TestFlight builds.
- **Other TestFlight users.** Anyone on TestFlight can enable the feature with their own key. Every request carries the zero-retention restriction whatever their account allows.

### Decided by default, not discussed

These were filled in while writing this document. Change them freely.

- A proposal is validated when the model submits it and again when it is applied. An invalid proposal is returned to the model as an error and is never shown for approval.
- If applying fails partway, the agent stops, reports which operations were applied, and those remain undoable.
- A conversation is titled from its first message.
- Search results and long notes returned to the model are capped in size, with a way for the model to ask for more.
- The conversation list is reached from the chat header.

### Live checks and spend

Justin has one OpenRouter key, in 1Password, with no known spend cap. Live checks use a cheap model and a few short requests. Nothing loops against it unattended.

### This is a trial

Justin does not expect this to be the long-term implementation. The Rust crate is written so the loop and tools could serve other shells later, but nothing here commits to that.
