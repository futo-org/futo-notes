### Stream, events and request deadlines

- After connecting, the client opens the server's SSE stream
  (`GET /api/sync/events`) and pulls automatically on every `ready`/`change`
  event, so a remote edit appears **without a manual "Sync now"**. The stream
  state is NOT surfaced as a "Live" label — that label was removed everywhere
  (2026-06-04): it tracked the reconnect task being alive, not an
  authenticated stream, so it stayed lit while every request 401'd. Errors
  surface via the status/lastError line instead. On desktop, the live loop's
  error emits (`sync:live-state` with a `message`) also route through the same
  normalized transient/actionable classifier as every other desktop sync error
  — previously the message was dropped and a failing live loop stayed quiet until the (up to
  120 s) safety poll hit the same error. The loop distinguishes its two
  failure classes: a failed **cycle** on a healthy stream emits
  `status: "cycle-error"` (`live: true` — same class as a poll failure,
  cleared by the next clean sync) while a **stream** connect/read failure
  emits `status: "reconnecting"` (`live: false`, cleared when the stream
  reconnects or on dismiss — deliberately NOT by a clean poll, which proves
  syncing works but not that the stream recovered). A stream that drops
  mid-read (`read: event stream closed`, `read: event stream idle timeout`)
  is transient like a refused connect: it toasts only if the stream stays
  down past the reconnect grace, not on every proxy close. → futo-notes-sync
  `session/` (`SyncSessionListener::on_error`), `SyncClient::start_live`
  (native), `e2ee_start_live` + syncManager.svelte.ts (`handleLiveState`) +
  SyncStatusBar.svelte (desktop)
- Live sync **stops** rather than reconnecting when the hosted account refuses
  sync itself: a `403 account_pending_deletion` on the stream (by code — a bare
  `403` from a proxy still reconnects), or a cycle ending in a pending deletion,
  no region, or a revoked sign-in. Nothing a retry changes; the person restores
  the account, chooses a region or signs in. A cycle that meets one of these on
  any request ends there as that error, not as one failure per note.
  → `session/live/connected_stream.rs` `classify_cycle_error`,
  `session/live/runner.rs`; `a_pending_deletion_stops_sync_until_restored`
- The `change` event is a doorbell only (`{collectionId, currentVersion}`, no
  content); the client always pulls from its persisted `max_version` cursor, so
  it is robust to missed/duplicated events.
- The stream is lossy across disconnects (the server replays nothing), so the
  client also runs a ~45 s safety poll while connected, during reconnect
  backoff, and while a new stream handshake is pending. It reconnects with exponential backoff;
  a fresh `ready` drives a catch-up pull. This safety poll is also the only path
  that catches mutations the server emits no event for (collection
  create/delete, key rotation). The same Rust task runs on iOS and Android,
  so a proxy that never establishes SSE cannot strand native sync after launch.
  → `session/live/runner.rs`, guarded by
  `hung_event_handshake_still_runs_the_safety_poll`.
- **Every finite server request has a total deadline.** The auth-mode probe
  times out after 5 s; login, collection/key/object requests, deletes, and blob
  transfers with no known size use a 30 s total-request timeout. Known-size
  encrypted blob uploads and downloads add one second for each complete
  128 KiB of expected payload to that 30 s baseline (for example, 32 MiB gets
  286 s and 100 MiB gets 830 s). Uploads scale with the real ciphertext body
  length, uncapped, so a server configured above the default 100 MiB blob
  limit still gets fully provisioned uploads. Downloads scale with an expected
  size the client did not measure itself — ordinary pulls use the
  server-reported encrypted `size_bytes`, the conflict merge-base fetch uses
  the checkpoint-recorded plaintext size (a close proxy for the ciphertext) —
  so the expected size is capped at 100 MiB: a corrupt or hostile size cannot
  extend a download deadline beyond 830 s. The
  advisory `size_bytes` field itself degrades to unknown (30 s deadline) on an
  unparseable value instead of failing the pull. TCP connection establishment is
  bounded to 10 s. The SSE event stream uses a separate client with no
  total-request timeout so a healthy long-lived stream is never torn down at
  30 s. Its finite setup phases are still bounded: response headers and any
  non-success response body each get 30 s. Once a successful stream starts, the
  live loop's 90 s read-idle watchdog detects a stall. Stream bytes reset the
  watchdog and safety polls leave its deadline in place. This split prevents a
  server that accepts TCP and then stalls a finite response from leaving connect
  or sync pending forever without imposing a finite lifetime on a successful
  SSE body. →
  futo-notes-sync `server.rs`, guarded by
  `ordinary_requests_have_a_total_timeout`,
  `ordinary_response_bodies_have_a_total_timeout`,
  `auth_mode_uses_the_short_probe_timeout`,
  `blob_download_without_known_size_uses_the_base_request_timeout`,
  `blob_download_timeout_scales_with_expected_size`,
  `blob_upload_timeout_scales_with_payload_size`,
  `transfer_timeout_scales_with_expected_bytes`,
  `download_timeout_caps_untrusted_expected_size`,
  `upload_timeout_scales_past_the_download_cap`,
  `unparseable_size_bytes_degrades_to_none`,
  `merge_base_fetch_deadline_scales_with_checkpoint_size`,
  `event_stream_has_no_total_request_timeout`,
  `event_stream_response_headers_have_a_timeout`, and
  `event_stream_error_body_has_a_timeout`
