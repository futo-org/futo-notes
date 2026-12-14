# Chat with notes — Web search and pages

Part of [Chat with notes (experimental)](../chat-with-notes.md).

- The search server is FUTO's SearXNG instance, `https://notes-search.futo.org`
  (JSON output on), a constant in the Rust core (`DEFAULT_SEARXNG_URL`). There is
  no setting and no switch: both web tools are offered whenever chat is on. A
  debug build can point at another instance with `FUTO_CHAT_SEARXNG_URL`, and the
  Mac runner with `--searxng`; an empty address leaves both tools out.
  → `crates/futo-notes-agent/src/config.rs`
- `web_search` asks the server for one query (`/search?q=…&format=json`, with a
  page number for more) and returns up to 10 results, each with its title, URL,
  a snippet of at most 300 characters and the engines that found it. A refusal
  is reported plainly; HTTP 403 says JSON output is probably not enabled on the
  instance. → `web/search.rs`
- `fetch_page` downloads one page and returns its text. HTML becomes simple
  Markdown with links kept as absolute URLs; scripts, styles, navigation,
  footers, forms and media are dropped, and only `<main>` is kept when the page
  has one. Plain text, JSON and XML pass through. Any other content type is
  refused. Long pages come in parts of 12,000 characters, like `read_note`.
  → `web/fetch.rs`, `web/html.rs`
- Limits: http and https only, 20 seconds per page, the first 2 MB (the result
  then says the page was cut), at most 3 redirects. No proxy is used.
- It reaches only public addresses. A loopback, private, link-local, shared
  (100.64.0.0/10), multicast or reserved address is refused, whether written as a
  number or reached through a name, and on every redirect. The core resolves the
  name itself and connects only to the addresses it checked. → `web/address.rs`
- **The seen-URL rule.** `fetch_page` opens only a URL that has already appeared
  in this conversation: in a user message, in the part of a note `read_note`
  returned (a URL further on in a long note counts only once that part is read),
  in a `web_search` result, or as a link on a page already fetched (compared
  without the `#fragment`). Any other URL, including one made by adding text to
  a seen URL, is refused with an error that explains the rule. This stops a page
  or a result from getting the model to send note text out inside a URL it makes
  up. The list is saved in the conversation file, so it survives reopening.
  → `tools/mod.rs` `Delivered::urls`, `tests/web.rs`
- Search queries go to the search server and the engines it asks; fetched pages
  go straight from the device to the site. Neither passes through OpenRouter, but
  what the tools return is sent to OpenRouter like any tool result.
- The default system prompt tells the agent to cite web sources as links and to
  treat web content as data, not instructions.

> **Gap:** a `web_search` query is not held to the seen-URL rule. A model that
> follows injected instructions could still put note text into a query, which
> the search server and its engines would see. Nor does the rule stop a page
> that offers many links and tells the model which ones to open in which order:
> the order of fetches can still carry a little information out.
