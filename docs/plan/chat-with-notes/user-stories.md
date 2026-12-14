## User Stories

### Finding and enabling it

1. As a TestFlight user, I want an Experimental section in Settings, so that I can opt in to features that are not ready for everyone.
2. As an App Store user, I want no trace of the Experimental section, so that the app I installed is not cluttered with unfinished features.
3. As a developer, I want the Experimental section in debug builds, so that I can build and check the feature on the simulator.
4. As a TestFlight user, I want "Chat with notes" to be off until I turn it on, so that nothing leaves my device by default.
5. As a TestFlight user, I want a one-line caption under the toggle saying that notes the agent reads are sent to OpenRouter with my key, so that I know what turning it on means.
6. As a user, I want the chat button to disappear when I turn the toggle off, so that the notes list goes back to how it was.

### The key

7. As a user, I want to paste my OpenRouter key once, so that I do not have to enter it for every chat.
8. As a user, I want the key to survive force-quitting and relaunching the app, so that the feature keeps working.
9. As a user, I want the key kept in the device Keychain and never synced or written into the vault or a chat file, so that it cannot leak through my notes.
10. As a user, I want to clear or replace the key, so that I can rotate it.
11. As a user without a key, I want the chat screen to tell me to add one, so that I know why I cannot send a message.

### Choosing a model

12. As a user, I want to pick the model from a list, so that I can try different models.
13. As a user whose key only allows zero-retention models, I want the list limited to models that have a strict zero-retention endpoint and support tool calls, so that every model in it can work for me.
14. As a user, I want the list fetched live, so that it stays correct when models gain or lose zero-retention status.
15. As a user, I want the list limited to open-weight models and sorted by intelligence, tool-use or multilingual scores, or by date, with each model's scores and size shown, so that I can pick a capable model quickly.
16. As a user, I want a search field, so that I can reach a model I know by name.
17. As a user, I want my recently used models pinned at the top, so that switching back takes one tap.
18. As a user, I want the current model's name in the chat header, so that I always know which model I am talking to.
19. As a user, I want to switch model in the middle of a conversation, so that I can ask a second model the same follow-up.
20. As a user, I want each reply labelled with the model that wrote it, so that a mixed conversation stays readable.
21. As a user, I want a request for a model that cannot honour zero retention to fail with a plain message, so that my notes are never quietly routed somewhere else.

### Asking questions

22. As a user, I want to open the chat from a button beside the sync button on the notes list, so that it is one tap away.
23. As a user, I want to type a question and see the reply arrive as it is generated, so that I am not staring at a blank screen.
24. As a user, I want the agent to search my notes by keyword, so that it can find what is relevant.
25. As a user, I want the agent to run several different searches when the first one misses, so that wording differences do not hide a note.
26. As a user, I want the agent to list my folders and notes, so that it can orient itself in the vault.
27. As a user, I want the agent to read the full text of any note, so that its answers come from what I wrote.
28. As a user, I want the agent to know today's date and my folder tree from the start, so that "last week" and "my work folder" mean something.
29. As a user, I want replies to show basic formatting (bold, italic, code, links, simple lists and headings), so that they are readable.
30. As a user, I want the agent to cite notes as `[[Note title]]` links that I can tap, so that I can check its sources.
31. As a user, I want a tapped note to open on top of the chat with Back returning to the conversation, so that checking a source does not lose my place.

### Seeing what the agent does

32. As a user, I want every tool call shown as its own row with the tool name and arguments, so that I can see how the agent went about it.
33. As a user, I want to expand a tool row to see the raw result, so that I can tell whether a bad answer came from a bad search or a bad model.
34. As a user, I want the model's reasoning text shown when the model returns it, so that I can follow its thinking.
35. As a user, I want a footer on each reply with tokens, cost and time, so that I can compare models on more than quality.
36. As a user, I want errors shown with their raw detail, so that I can diagnose a failed request myself.
37. As a user, I want to see how full the model's context is, so that I know when to start a new chat.

### Controlling a run

38. As a user, I want a Stop button while the agent is working, so that I can cut off a run that is going nowhere.
39. As a user, I want the agent to pause and ask after 50 model calls on one message, so that a loop cannot spend without limit.
40. As a user, I want a reply that was cut off by backgrounding the app to be marked interrupted with a Retry button, so that I know it did not finish.

### Changing notes

41. As a user, I want the agent to be able to propose creating a note, so that it can write things up for me.
42. As a user, I want the agent to be able to propose editing a note, so that it can fix or extend what I wrote.
43. As a user, I want the agent to be able to propose deleting, renaming and moving notes, so that it can tidy the vault.
44. As a user, I want a new or moved note to be able to go into a folder that does not exist yet, so that the agent can organise notes without a separate step.
45. As a user, I want nothing to change until I approve, so that the agent can never alter my notes on its own.
46. As a user, I want all the changes for one task presented as one proposal with one approval, so that ten deletes do not mean ten prompts.
47. As a user, I want the proposal card to list every operation, so that I can see everything before I approve.
48. As a user, I want an edit shown as a diff and a new note shown in full, so that I am approving something I have read.
49. As a user, I want to reject a proposal and say why, so that the agent can try again with my correction.
50. As a user, I want no "always allow" option yet, so that every change is a deliberate decision while this is experimental.
51. As a user, I want an edit to be refused if the note changed after the agent read it, so that the agent never overwrites something it has not seen.
52. As a user, I want approved changes to appear in the notes list and to sync like any change I make by hand, so that my other devices stay consistent.
53. As a user, I want an Undo button on every applied proposal, so that I can reverse a mistake I notice a moment later.
54. As a user, I want Undo to leave alone any note that has changed since the agent wrote it, and tell me so, so that undoing never destroys newer work.

### Conversations

55. As a user, I want my conversations saved on the device, so that I can come back to one later.
56. As a user, I want a list of past conversations and a New chat button, so that I can keep topics apart.
57. As a user, I want conversations kept outside the vault, so that they do not sync and do not show up in note search.

### Tuning

58. As a user, I want to edit the system prompt in Experimental settings, so that I can try different instructions without waiting for a build.
59. As a user, I want to reset the system prompt to the built-in default, so that a bad edit is easy to recover from.

### Voice

60. As a user, I want a mic button in the chat composer, so that I can ask by voice.
61. As a user, I want to tap to start and tap to stop, so that I control exactly what is recorded.
62. As a user, I want the transcript placed in the text field for me to edit and send, so that a misheard question never goes out on its own.
63. As a user, I want better accuracy than the iOS keyboard dictation, so that I can rely on voice.
64. As a user, I want the speech model downloaded the first time I tap the mic, after being told its size, so that the app does not grow for people who never use it.
65. As a user, I want to see download progress, so that I know when voice is ready.
66. As a user, I want to delete the downloaded speech model, so that I can get the storage back.
67. As a user, I want the audio discarded after transcription, so that no recordings pile up on the device.

### Development

68. As a developer, I want to run the same agent from a terminal on the Mac against a folder of notes, so that I can try a model or a prompt in seconds.
69. As a developer, I want the agent loop exercised end to end without a phone, so that problems are found before a TestFlight build.

