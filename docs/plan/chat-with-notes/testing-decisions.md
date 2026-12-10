## Testing Decisions

- A good test here drives the agent through its public session interface and asserts what a user would observe: the events emitted, the state of the vault, and what the model was sent next. It does not assert on parser internals or loop structure.
- There is one test seam: the agent session, run against a real vault in a temporary directory and an in-process stand-in for the OpenRouter endpoint that serves scripted streaming responses. The streaming parser is covered through this seam by scripting awkward streams, not by testing the parser on its own.
- The tests are a handful, offline, with no network and no key. They cover:
  - a tool-call request whose arguments arrive split across chunks, with keep-alive comment lines in between;
  - an error delivered inside a successful streaming response;
  - a proposal that is approved: the vault changes and the mutations are reported;
  - a proposal that is rejected with a reason: the vault is untouched and the model receives the reason;
  - an edit whose find text is missing or ambiguous: refused, vault untouched;
  - undo of an applied proposal, including a deleted note coming back;
  - undo skipping a note that changed after the agent wrote it;
  - stopping a run mid-stream.
- Prior art: the sync crate's tests that run against an in-process stub server, including its live-stream test, and the store crate's tests that work on a temporary vault.
- Nothing automated spends against a real key.
- Live behavior is checked by hand from the Mac runner and the simulator with the real key: a few short requests on a cheap model. These checks pin down the two things the documentation does not: the response for a model with no zero-retention endpoint, and the exact streaming shape of tool calls.
- The iOS screens have no automated tests. They are checked by hand on a debug build against the debug vault.
- The TestFlight channel check can only be confirmed on a real TestFlight install and a real App Store install. That is a human checklist item.

