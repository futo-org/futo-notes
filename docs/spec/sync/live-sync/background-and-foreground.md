### Background and foreground

- The live stream is paused when the app is backgrounded and resumed on
  foreground (re-foregrounding gets a fresh `ready` → catch-up). → Android
  `SyncManagerProcess.kt` `activityStarted`/`activityStopped`; iOS `FutoNotesApp`
  `scenePhase` (`SyncManager.pauseLive`/`resumeLiveAsync`).
- _(native shells)_ Backgrounding stops live sync gracefully (`stop_live_and_wait`),
  never abruptly, so a sync cycle already under way finishes and keeps the version the
  server gave its upload. → Android `SyncManager.pauseLive`
  (`backgroundingStopsLiveSyncGracefully`); iOS `SyncManager.pauseLive`;
  `a_graceful_stop_mid_upload_lets_the_cycle_finish` (server_integration)
- _(iOS)_ Backgrounding holds a background task until the graceful stop returns, and the
  expiration handler ends it synchronously if iOS reclaims the time first. →
  `SyncPauseBackgroundTask`
- _(native shells)_ Backgrounding retires the live listener: the stopped task's late
  callbacks no longer touch live, error or session state. → Android
  `SyncManager.liveListener` (`aStoppedListenersLateCallbacksAreIgnored`,
  `aRetiredListenerProjectsItsLastSummaryAndNothingElse`); iOS `SyncManager.pauseLive`,
  `SyncManager.accepts`
- _(native shells)_ A retired listener's sync summary is still projected (list refresh,
  open-editor reload), because its last cycle may have written a pulled change to disk. →
  Android `SyncManager.LiveListener.onSynced`; iOS `LiveListener.onSynced`
- _(iOS)_ A foreground start waits for the last pause's stop to reach the engine first,
  and only the newest start request goes ahead, so one start per foreground reaches the
  engine. → `SyncManager.startLive` (`twoBouncesMakeOneStart`)
- _(iOS)_ A manual sync that finishes in the foreground while live sync is stopped
  starts it. → `SyncManager.syncNow` (`manualSyncRestartsLive`)
- _(Android)_ One sync manager and session per vault per process: a recreated activity
  (Back at the root, fold, split-screen, keyboard attached, "Don't keep activities")
  re-attaches to its predecessor's session and opens no second one; a reset there waits
  for the cycle the backgrounding stop is finishing. → `SyncManagerProcess.kt` `forVault`
  (`aRecreatedActivityOpensNoSecondSession`, `aResetAfterRecreationWaitsForTheDrainingCycle`)
- _(Android)_ Opening another vault root gets a fresh manager, which reads the stored server
  and credentials anew; the old one is retired: work queued on it is refused, and a new
  session on its vault opens only after its operation in flight ends and its session stops.
  → `SyncManagerProcess.kt` `retire` (`aReplacedManagersRestoreFinishesBeforeTheNextOneOpens`)
- _(Android)_ A restore, connect or heal waits for older managers' retirements and draining
  stops before it takes its gate and reads the stored server and password, so it reads
  what an old connect or reset left and two retirements never wait on each other. →
  `SyncManagerProcess.kt` `runAccessAfterDrains` (`twoRetirementsNeverWaitOnEachOther`)
- _(Android)_ Every activity with the vault open receives each sync summary; one that lands
  while none is attached is held and handed to the next store that attaches. →
  `SyncManagerProcess.kt` `attachStore` (`aDrainingCyclesSummaryReachesTheRecreatedStore`,
  `everyAttachedStoreGetsTheSummary`)
- _(Android)_ Live sync pauses when the last started activity stops, so an old activity
  stopping after its replacement started does not pause it; a vault that opens after the
  app went to the background does not go live there. → `SyncManagerProcess.kt`
  (`theOldActivitysLateStopDoesNotPauseTheNewOne`, `aVaultBoundWhileBackgroundedDoesNotGoLive`)
- _(Android)_ A foreground resume does not start live sync a second time while a start is
  still connecting. → `SyncManager.liveListener`
  (`aResumeBeforeTheStreamConnectsStartsNoSecondTask`)
- _(Android)_ A connect that replaces the session this manager holds (auth recovery)
  opens the new one only after the old one's cycle has finished. →
  `SyncManager.retireClient` (`aHealAfterRecreationWaitsForTheDrainingCycle`)
- _(Android)_ A reset, a new session or a storage move waits for every backgrounding stop
  still finishing in the process, even one whose client was since forgotten (a Disconnect
  cancelled by leaving Settings, a revoked hosted session). → `SyncManagerProcess.kt`
  `awaitDrainingStops` (`aResetAfterACancelledDisconnectStillWaitsForTheDrainingCycle`)
- A graceful stop also waits for every live task an earlier graceful stop took and is
  still finishing, so no stop returns while one could still start a cycle. →
  `session/mod.rs` (`a_second_graceful_stop_waits_for_the_task_the_first_one_took`)
- A graceful stop asks the live task to stop when it is called, not when its future first
  runs, so a later stop never waits on a task nobody told to stop. → `session/mod.rs`
  (`a_stop_not_yet_awaited_does_not_block_a_later_one`)
- A stop asked for during a live cycle ends the live task as soon as that cycle ends; a
  timer or safety poll that came due meanwhile does not run another. →
  `session/live/runner.rs` (`a_pending_stop_wins_over_a_due_safety_poll`)

> **Gap:** _(native shells)_ An edit saved within the live loop's 1 s debounce right
> before the app goes to the background is not sent by the stop; it uploads at the next
> foreground's catch-up.

> **Gap:** _(native shells)_ A disconnect or reset right after returning to the foreground waits
> for the retiring live cycle to finish, which request timeouts bound (minutes for a
> stalled large upload).

- A stop wins over any start asked for before it: a `stop_live` (or
  `stop_live_and_wait`, or the stop inside connect/resume/disconnect) that
  lands after `start_live` was called but before the start ran voids that start,
  which then returns success without opening a stream — so backgrounding the app
  right after a foreground cannot leave live sync running in the background
  (#278). A start asked for after the stop runs normally. → futo-notes-sync
  `SyncSession::start_live`, guarded by
  `stop_live_voids_a_start_live_that_has_not_run_yet` and
  `stop_live_before_the_queued_start_live_runs_leaves_no_live_task` (FFI)
- Live sync is wired on native **Android and iOS** — both implement the Rust FFI
  `SyncEventListener` callback over the same `start_live`/`stop_live`. → SyncScreen.kt
  (Android), SyncManager.swift + SyncView.swift (iOS)
- A native shell never starts live sync while the app is in the background. A
  start asked for before the app was backgrounded — the one after a connect's
  first cycle, or a foreground resume still waiting behind other sync work — is
  dropped if the app is in the background when its turn comes, and the next
  foreground starts live sync instead. → Android
  `SyncManager.startLiveInForeground` (SyncManagerLifecycleTest.kt); iOS
  `SyncManager.startLive` (SyncManagerLiveLifecycleTests.swift)
