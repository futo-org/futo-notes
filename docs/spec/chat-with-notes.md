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

- [Settings, the list button and what the agent does](chat-with-notes/settings-and-screen.md)
- [Transcript and proposals](chat-with-notes/transcript-and-proposals.md)
- [Web search and pages](chat-with-notes/web-search.md)
- [Conversations, backgrounding and the model picker](chat-with-notes/conversations.md)
- [Voice input, puppet verbs and FFI exports](chat-with-notes/voice-and-tooling.md)
