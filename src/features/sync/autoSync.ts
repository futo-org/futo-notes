import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { hasFileSystem, isTauri } from '$lib/platform';
import { errorText } from '$shared/errorText';
import {
  syncE2eeAuto,
  isE2eeConfigured,
  ensureLiveSync,
  stopLiveSync,
  notifyNoteChanged,
  whenSyncCredentialsSettled,
  type SyncSummary,
} from './syncServiceE2ee';
import { syncStopReason } from './syncErrorClassification';
import { refreshNetworkLink } from './networkLink';

export type { SyncSummary } from './syncServiceE2ee';

const POLL_INTERVAL_MS = 15_000;
const LIVE_CONNECTED_POLL_INTERVAL_MS = 120_000;
// The first cycle is driven by `whenSyncCredentialsSettled()`, not by a clock —
// launch should sync as soon as it CAN. This timer only covers a host that
// never runs the boot credential hook at all, which would otherwise leave a
// session with no first cycle and nothing to start the retry ladder.
//
// It replaced a flat 8s deferral, which was measured at 8.6s from process start
// to the first cycle. That deferral shipped in the April 2026 iOS perf pass
// ("so sync stops competing with first-paint and touch dispatch") for a mobile
// shell that no longer runs this code: mobile is native, and `platformName` is
// only ever 'tauri' or 'web' here.
const INITIAL_SYNC_FALLBACK_DELAY_MS = 8_000;
const RESUME_COOLDOWN = 10_000;
const BACKGROUND_SYNC_RETRY_DELAY = 1_000;
const INITIAL_RETRY_DELAYS = [4_000, 8_000, 16_000, 30_000, 30_000];

export interface AutoSyncCallbacks {
  onSyncComplete: (summary: SyncSummary, trigger: SyncTrigger) => void;
  onSyncError: (error: Error, trigger: SyncTrigger) => void;
  flushPendingSave: () => Promise<void>;
  shouldDeferSync?: () => boolean;
  onSyncStateChange?: (syncing: boolean) => void;
  onOfflineChange?: (offline: boolean) => void;
}

let callbacks: AutoSyncCallbacks | null = null;
let flushPendingSaveFn: (() => Promise<void>) | null = null;
let syncing = false;
let paused = false;
let autoPaused = false;
let lastSyncTime = 0;
let cleanupFns: Array<() => void> = [];
let initialSyncTimer: number | null = null;
let initialSyncFired = false;
let initialRetryTimer: number | null = null;
let initialRetryCount = 0;
let backgroundRetryTimer: number | null = null;
let pollTimer: number | null = null;
let liveConnected = false;
let liveStateUnlisten: UnlistenFn | null = null;
// Set by a cycle that failed in a way only the person can fix (a hosted
// account pending deletion, a session signed out elsewhere: `syncStopReason`).
// Background triggers then send nothing — a poll would only meet the same
// 403 or 401 every 15 seconds — until a cycle the person started (Sync now,
// restoring the account, signing in again) succeeds.
let stoppedUntilAsked = false;

export type SyncTrigger = 'manual' | 'poll' | 'resume' | 'initial';

const reportedSyncErrors = new WeakSet<Error>();

export function wasSyncErrorReported(e: unknown): boolean {
  return e instanceof Error && reportedSyncErrors.has(e);
}

function isBackgroundTrigger(trigger: SyncTrigger): boolean {
  return trigger === 'poll' || trigger === 'resume' || trigger === 'initial';
}

async function performSync(
  trigger: SyncTrigger,
  options: { propagateErrors?: boolean; requireExecution?: boolean } = {},
): Promise<SyncSummary | null> {
  const backgroundTrigger = isBackgroundTrigger(trigger);
  if (stoppedUntilAsked && backgroundTrigger) return null;
  if (!navigator.onLine) {
    callbacks?.onOfflineChange?.(true);
    if (backgroundTrigger) scheduleBackgroundRetry(trigger);
    return null;
  }
  const blockedByAutoPause = autoPaused && backgroundTrigger;
  // `isE2eeConfigured()` answers "there is a vault set up to sync", not "a
  // session is live" — a hosted vault whose launch connect failed still counts,
  // and `syncE2eeAuto` rebuilds its session on the way in. That is deliberately
  // the only place a hosted reconnect happens: every trigger below already ends
  // up here, and the initial/background retry ladders already re-run it, so the
  // launch-offline case needs no scheduler of its own. → syncServiceE2ee
  if (syncing || paused || blockedByAutoPause || !callbacks || !isE2eeConfigured()) {
    if (
      !options.requireExecution &&
      backgroundTrigger &&
      callbacks &&
      isE2eeConfigured() &&
      (syncing || paused || blockedByAutoPause)
    ) {
      scheduleBackgroundRetry(trigger);
    }
    if (options.requireExecution) {
      if (syncing) throw new Error('Sync already in progress');
      if (!callbacks) throw new Error('Sync system not initialized');
      throw new Error('Sync not configured');
    }
    return null;
  }
  if (backgroundTrigger && callbacks.shouldDeferSync?.()) {
    scheduleBackgroundRetry(trigger);
    return null;
  }
  syncing = true;
  callbacks.onSyncStateChange?.(true);
  try {
    // No real network link: say offline now, rather than spin through a cycle
    // that will time out; a link that came back clears it. The cycle runs
    // either way; only its label changes.
    callbacks.onOfflineChange?.(!(await refreshNetworkLink()));
    if (trigger === 'manual') {
      await callbacks.flushPendingSave();
    }
    const summary = await syncE2eeAuto();
    lastSyncTime = Date.now();
    stoppedUntilAsked = false;
    cancelInitialRetry();
    cancelBackgroundRetry();
    callbacks.onSyncComplete(summary, trigger);
    if (!autoPaused) void ensureLiveSync();
    return summary;
  } catch (e) {
    const error = e instanceof Error ? e : new Error(errorText(e));
    // The link may have gone (or come back) during the cycle; the manager labels
    // this failure offline or reconnecting from the fresh answer.
    await refreshNetworkLink();
    if (syncStopReason(error)) {
      stoppedUntilAsked = true;
      cancelInitialRetry();
      cancelBackgroundRetry();
      void stopLiveSync();
    }
    callbacks.onSyncError(error, trigger);
    reportedSyncErrors.add(error);
    if (options.propagateErrors) throw error;
    return null;
  } finally {
    syncing = false;
    callbacks.onSyncStateChange?.(false);
  }
}

export function notifySaved(): void {
  if (!callbacks || !isE2eeConfigured()) return;
  if (!autoPaused) void notifyNoteChanged();
}

export function pauseSync(): void {
  paused = true;
}
export function resumeSync(): void {
  paused = false;
}

export async function pauseAutoSync(): Promise<void> {
  autoPaused = true;
  await stopLiveSync();
}
export function resumeAutoSync(): void {
  autoPaused = false;
  void ensureLiveSync();
}

/** A sync run is in flight right now. */
export function isSyncing(): boolean {
  return syncing;
}

export async function waitForSyncIdle(): Promise<void> {
  while (syncing) {
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

export async function requestSync(): Promise<SyncSummary> {
  if (!isE2eeConfigured()) throw new Error('Sync not configured');
  if (!callbacks) {
    if (flushPendingSaveFn) await flushPendingSaveFn();
    return await syncE2eeAuto();
  }
  if (syncing) await waitForSyncIdle();
  const summary = await performSync('manual', { propagateErrors: true, requireExecution: true });
  if (!summary) {
    throw new Error(
      navigator.onLine ? 'Manual sync did not execute' : 'Offline — reconnect to sync',
    );
  }
  return summary;
}

function handleResume(): void {
  if (!isE2eeConfigured()) return;
  if (Date.now() - lastSyncTime < RESUME_COOLDOWN) return;
  void performSync('resume');
}

function currentPollIntervalMs(): number {
  return liveConnected ? LIVE_CONNECTED_POLL_INTERVAL_MS : POLL_INTERVAL_MS;
}

function setLiveConnected(next: boolean): void {
  if (liveConnected === next) return;
  liveConnected = next;
  if (pollTimer !== null) startPolling();
}

async function startLiveStateListener(): Promise<void> {
  if (!isTauri || liveStateUnlisten) return;
  try {
    liveStateUnlisten = await listen<{ live: boolean; status: string; message?: string }>(
      'sync:live-state',
      (event) => setLiveConnected(Boolean(event.payload.live)),
    );
  } catch (err) {
    console.warn('Live sync state listener failed:', err);
  }
}

function startPolling(): void {
  stopPolling();
  pollTimer = window.setTimeout(() => {
    pollTimer = null;
    if (isE2eeConfigured() && !syncing && !paused && !autoPaused) {
      void performSync('poll');
    }
    if (callbacks) startPolling();
  }, currentPollIntervalMs());
}

function stopPolling(): void {
  if (pollTimer !== null) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }
}

function cancelBackgroundRetry(): void {
  if (backgroundRetryTimer !== null) {
    clearTimeout(backgroundRetryTimer);
    backgroundRetryTimer = null;
  }
}

function scheduleBackgroundRetry(trigger: SyncTrigger): void {
  if (!callbacks || !isE2eeConfigured() || !isBackgroundTrigger(trigger)) return;
  if (backgroundRetryTimer !== null) return;
  backgroundRetryTimer = window.setTimeout(() => {
    backgroundRetryTimer = null;
    void performSync(trigger);
  }, BACKGROUND_SYNC_RETRY_DELAY);
}

function cancelInitialSyncTrigger(): void {
  if (initialSyncTimer !== null) {
    clearTimeout(initialSyncTimer);
    initialSyncTimer = null;
  }
}

/** The session's one first cycle, whichever trigger got here first. */
function runInitialSync(): void {
  if (initialSyncFired || !callbacks) return;
  initialSyncFired = true;
  cancelInitialSyncTrigger();
  void performSync('initial').then((summary) => {
    if (!summary) scheduleInitialRetry();
  });
}

function cancelInitialRetry(): void {
  if (initialRetryTimer !== null) {
    clearTimeout(initialRetryTimer);
    initialRetryTimer = null;
  }
  initialRetryCount = 0;
}

function scheduleInitialRetry(): void {
  if (initialRetryCount >= INITIAL_RETRY_DELAYS.length) return;
  const delay = INITIAL_RETRY_DELAYS[initialRetryCount];
  initialRetryCount++;
  initialRetryTimer = window.setTimeout(() => {
    initialRetryTimer = null;
    void performSync('initial').then((summary) => {
      if (!summary) scheduleInitialRetry();
    });
  }, delay);
}

export function startAutoSync(cb: AutoSyncCallbacks): void {
  callbacks = cb;
  flushPendingSaveFn = cb.flushPendingSave;
  cancelBackgroundRetry();
  cancelInitialSyncTrigger();
  initialSyncFired = false;

  if (!hasFileSystem) return;

  if (!navigator.onLine) callbacks.onOfflineChange?.(!navigator.onLine);
  const offlineHandler = () => {
    callbacks?.onOfflineChange?.(true);
  };
  const onlineHandler = () => {
    callbacks?.onOfflineChange?.(false);
    void performSync('resume');
  };
  window.addEventListener('offline', offlineHandler);
  window.addEventListener('online', onlineHandler);
  cleanupFns.push(() => {
    window.removeEventListener('offline', offlineHandler);
    window.removeEventListener('online', onlineHandler);
  });

  void startLiveStateListener();
  startPolling();

  // Sync the moment it is possible to sync — the boot credential load is the
  // only thing the first cycle actually waits on. Both paths funnel through
  // `runInitialSync`, which runs once.
  void whenSyncCredentialsSettled().then(runInitialSync);
  initialSyncTimer = window.setTimeout(runInitialSync, INITIAL_SYNC_FALLBACK_DELAY_MS);

  const handler = () => {
    if (document.visibilityState === 'visible') {
      handleResume();
    }
  };
  document.addEventListener('visibilitychange', handler);
  cleanupFns.push(() => document.removeEventListener('visibilitychange', handler));

  const focusHandler = () => handleResume();
  window.addEventListener('focus', focusHandler);
  cleanupFns.push(() => window.removeEventListener('focus', focusHandler));
}

export function stopAutoSync(): void {
  stopPolling();
  liveStateUnlisten?.();
  liveStateUnlisten = null;
  liveConnected = false;
  lastSyncTime = 0;
  stoppedUntilAsked = false;
  cancelInitialSyncTrigger();
  initialSyncFired = false;
  cancelInitialRetry();
  cancelBackgroundRetry();
  for (const fn of cleanupFns) fn();
  cleanupFns = [];
  callbacks = null;
}
