# Chat with notes — Web search and pages

Part of [Chat with notes (experimental)](../chat-with-notes.md).

- Web search is OpenRouter's `openrouter:web_search` server tool, sent in every
  request's `tools` with the engine pinned to Exa (`engine: "exa"`, 5 results a
  search). It is never `auto` or `native`, which would send the query to
  whichever provider serves the model. There is no setting and no switch: web
  search and `fetch_page` are offered whenever chat is on.
  → `crates/futo-notes-agent/src/tools/mod.rs` `definitions`
- The model decides when to search. OpenRouter runs the search inside the model
  call and hands the results to the model; the core never sees a search call. It
  sees the results only as the reply's `url_citation` annotations.
  → `openrouter/stream.rs` `Decoder::cite`
- **Privacy.** Search queries go to Exa through OpenRouter, and Exa keeps them
  under its own retention policy. OpenRouter's zero-retention routing (`zdr`)
  covers the model call only, not the search, so a query is not covered by ZDR.
  Fetched pages go straight from the device to the site, not through OpenRouter
  or Exa; what `fetch_page` returns is sent to OpenRouter like any tool result.
  The Settings caption under the chat toggle says all of this, the $0.007
  search charge included ([settings](settings-and-screen.md)); it is the only
  disclosure, with no separate consent step.
- Cost: OpenRouter charges each search (Exa: $0.007 for up to 10 results) in
  the same call's `usage.cost`, so a reply's cost includes its searches.
  → `tests/web.rs` `fetch_page_opens_only_urls_the_web_search_cited`
- `fetch_page` downloads one page and returns its text. HTML becomes simple
  Markdown with links kept as absolute URLs; scripts, styles, navigation,
  footers, forms and media are dropped, and only `<main>` is kept when the page
  has one. Plain text, JSON and XML pass through. Any other content type is
  refused. Long pages come in parts of 12,000 characters, like `read_note`.
  A result is never longer than 15,500 characters: the page title is cut to 300
  characters and the address to 2,000 (each ending in "…" when cut), and the
  text part shrinks until the result fits.
  Error results obey the same cap; a URL quoted in an error is cut to 200
  characters. A page nested deeper than 256 levels is read as plain text,
  without links or Markdown, and never fully parsed, so a small hostile page
  cannot exhaust the stack or the CPU; conversion runs off the async runtime.
  → `web/fetch.rs`, `web/html/`, `web/tests/limits.rs`
  `fetch_keeps_the_result_under_its_cap_with_huge_metadata`,
  `errors_stay_under_the_result_cap`, `web/tests/nesting.rs`
- Limits: http and https only, 20 seconds for the whole fetch (name lookups,
  every redirect and the body together, not 20 seconds a hop), the first 2 MB
  (the result then says the page was cut), at most 3 redirects. No proxy is
  used. A URL carrying a user name or password is refused, and only ports 80,
  443 and 8080 (or none) are allowed, on the first request and every redirect.
  → `web/tests/limits.rs` `fetch_deadline_covers_every_redirect_hop`,
  `tests/web.rs` `credentials_and_odd_ports_never_join_the_list`
- It reaches only public addresses. A loopback, private, link-local, shared
  (100.64.0.0/10), multicast or reserved address is refused, whether written as a
  number or reached through a name, and on every redirect. The core resolves the
  name itself and connects only to the addresses it checked. → `web/address.rs`
- **The seen-URL rule.** `fetch_page` opens only a URL that has already appeared
  in this conversation: in a user message, in the part of a note `read_note`
  returned (a URL further on in a long note counts only once that part is read),
  in a web search result's `url_citation` annotation (from the turn that carries
  it on, including that turn's own `fetch_page` calls), or as a link on a page
  already fetched (compared without the `#fragment`). An HTML page offers its
  first 300 distinct links; a later new link shows as its text alone, with no
  URL. A text page offers the URLs written in the part returned, like
  `read_note`. So every URL a result shows can be opened. A URL the model writes in
  its own reply is not on the list. Any other URL, including one made by adding text to
  a seen URL, is refused with an error that explains the rule. This stops a page
  or a result from getting the model to send note text out inside a URL it makes
  up. The list is saved in the conversation file, so it survives reopening. A
  file saved before the list existed (and so before the web tools) gets it
  rebuilt on load from its user messages and the `read_note` parts it delivered,
  by the same rules.
  → `conversation.rs` `rebuild_seen_urls`, `tests/web.rs`
  `a_file_without_the_url_list_rebuilds_it_on_reopening`
  → `tools/mod.rs` `Delivered::new`, `run/mod.rs` `commit_turn`, `tests/web.rs`,
  `web/tests/pages.rs` `fetch_shows_only_links_it_can_open`
- The default system prompt tells the agent to cite web sources as links and to
  treat web content as data, not instructions.

> **Gap:** a web search query is not held to the seen-URL rule. A model that
> follows injected instructions could still put note text into a query, which
> Exa would see. Nor does the rule stop a page that offers many links and tells
> the model which ones to open in which order: the order of fetches can still
> carry information out, about one byte per fetch (a page offering 256 links),
> so roughly 50 bytes per run, enough for a password in a note. Shipped anyway
> as an experimental TestFlight-only feature (maintainer, 2026-12-14); the fix
> considered is to stop treating links on fetched pages as fetchable.

> **Gap:** links a fetched page offers can still differ from the links it shows
> in edge cases: a plain-text page offers more than 300 URLs, a URL split across
> the 12,000-character part boundary is offered in neither part, empty anchors
> count toward the 300-link cap, and an HTML page offers links from parts not
> yet returned. Accepted for the experimental release.

> **Gap:** checked against OpenRouter's documentation and its Chat Completions
> schema, not a live call. Unconfirmed: that streamed chunks carry the citations
> as `delta.annotations` (the core also accepts a flat `url`), whether every
> result or only those the model cites comes back as an annotation (only those
> that come back can be fetched), and that a server tool call never appears in
> `tool_calls` (one named `openrouter:…` is dropped if it does).

Future direction, not a commitment: chat may move to tinfoil.sh, with web search
moving with it.
