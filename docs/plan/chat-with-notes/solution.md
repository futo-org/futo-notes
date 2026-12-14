## Solution

On TestFlight builds, Settings gains an Experimental section. Turning on "Chat with notes" there adds a button beside the sync button on the notes list. The button opens a chat with an agent that can search and read any note in the vault and answer from what it finds, citing notes as tappable links. It can also search the web (OpenRouter's web search, run by Exa) and read web pages, citing them as links; it may open only pages whose address already appeared in the conversation.

The agent uses my own OpenRouter key and a model I choose from a list limited to zero-retention, tool-capable models. It can also propose changes to notes (create, edit, delete, rename, move). Nothing is changed until I approve the whole proposal on one card that shows everything it would do, and every applied proposal can be undone.

The chat runs in a debug style: every tool call, its arguments and its raw result are visible, and each reply shows which model wrote it, how many tokens it used, what it cost and how long it took.

A mic button in the composer records speech and turns it into text with an on-device model that is downloaded the first time it is used.

