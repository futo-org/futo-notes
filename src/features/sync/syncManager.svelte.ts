import { listen } from '@tauri-apps/api/event';
import { isTauri } from '$lib/platform';
import type { NoteSession } from '$features/notes/noteSession.svelte';
import { writeSuppressor } from '$lib/platform/writeSuppression';
import { reportFolderOwnerRefusal } from '$lib/platform/tauri/vaultCommands';
import { createSyncCoordinator, type SyncCoordinator } from './syncCoordinator';
import type { FileChangeEvent } from '$lib/platform/types';
import type { SyncSummary } from './syncServiceE2ee';
import { startAutoSync, stopAutoSync, notifySaved, type SyncTrigger } from './autoSync';
import { createExternalChangeCoordinator } from './createExternalChangeCoordinator';
import {
  classifySyncError,
  isCertificateRejection,
  syncErrorDedupeKey,
  syncStopReason,
  type SyncErrorClass,
} from './syncErrorClassification';
import { networkLinkUp, refreshNetworkLink } from './networkLink';
import { recordWriteRefusal } from './hostedWriteRefusal.svelte';
import { createSyncCompletionReconciler } from './reconcileSyncCompletion';
import type { WriteRefusalOutput } from './syncContract.generated';
import { resolveLocalizedMessage, type LocalizedMessage } from '$shared/localization';
import type { ToastMessage } from '$shared/notifications/toastBus.svelte';

export interface SyncManagerDeps {
  session: NoteSession;
  showToast: (message: ToastMessage) => void;
  /** A note the cycle relocated: the tabs showing it follow. The open note's session
   *  follows its editor instead, whose attachment the store moved with the note. */
  onRename: (fromId: string, toId: string) => void;
  pruneTabsForDeletedIds: (goneIds: string[]) => void;
}

export interface SyncManager {
  readonly syncStatusMessage: string;
  readonly syncIndicatorVisible: boolean;
  readonly syncOffline: boolean;
  readonly syncError: boolean;
  readonly syncErrorMessage: string;
  readonly reconnecting: boolean;
  readonly live: boolean;

  enqueueFileChange: (event: FileChangeEvent) => void;

  handleEditorFocusChange: (focused: boolean) => Promise<void>;
  handleEditorCompositionEnd: () => Promise<void>;

  notifySaved: () => void;

  clearSyncError: () => void;

  start: () => () => void;

  handleSyncComplete: (summary: SyncSummary, trigger?: SyncTrigger) => Promise<void>;
  handleFileChange: (event: FileChangeEvent) => Promise<void>;
  handleLiveState: (payload: LiveStatePayload) => void;
}

export interface LiveStatePayload {
  live: boolean;
  status: string;
  message?: string;
}

export type SyncErrorSource = 'sync' | 'stream';

// The 2026-08-24 post-wake tailnet outage recovered after 2m34s. Three
// minutes keeps that canonical transient failure quiet while ensuring a dead
// server still becomes actionable during the same working session.
const RECONNECTING_GRACE_MS = 180_000;

/**
 * What the sync status line says about a failed cycle.
 *
 * A refused write is not a fault: nothing is broken, the account simply may
 * not write, so it says so in its own words wherever the person happens to be
 * — not "Sync completed with errors", which sent people looking for a server
 * problem (ADR 0003 decision 8). Which refusal it is was decided in Rust
 * (`futo_notes_sync::WriteRefusal`); this only chooses the sentence, the way
 * the iOS and Android status lines choose theirs. A certificate rejection is
 * reported as such from either source (sync.md).
 */
function syncErrorForSource(
  source: SyncErrorSource,
  writeRefusal: WriteRefusalOutput | null = null,
  message = '',
): LocalizedMessage {
  if (writeRefusal === 'subscriptionRequired')
    return { path: 'sync.errors.writePausedSubscription' };
  if (isCertificateRejection(message)) return { path: 'sync.errors.certificateNotTrusted' };
  const stopped = syncStopReason(message);
  if (stopped) return stopped;
  return source === 'stream'
    ? { path: 'sync.errors.liveUnavailable' }
    : { path: 'sync.errors.completedWithErrors' };
}

function specificFileFailure(summary: SyncSummary): LocalizedMessage | null {
  const oversized = summary.failures
    .filter((failure) => failure.kind === 'upload' && failure.statusCode === 413)
    .map((failure) => failure.filename);
  const rejected = summary.failures
    .filter((failure) => failure.kind === 'rejected')
    .map((failure) => failure.filename);
  if (oversized.length && rejected.length)
    return {
      path: 'sync.errors.uploadsTooLargeAndUnsupported',
      arguments: {
        oversized: oversized.join(', '),
        unsupported: rejected.join(', '),
      },
    };
  if (oversized.length)
    return { path: 'sync.errors.uploadsTooLarge', arguments: { filenames: oversized.join(', ') } };
  if (rejected.length)
    return { path: 'sync.errors.unsupportedPaths', arguments: { filenames: rejected.join(', ') } };
  return null;
}

function createSyncFailureState(showToast: (message: ToastMessage) => void) {
  let syncError = $state(false);
  let syncErrorMessage = $state<LocalizedMessage | null>(null);
  let syncErrorDiagnostic = '';
  let reconnecting = $state(false);
  const syncErrors: Partial<Record<SyncErrorSource, string>> = {};
  // Kept beside the diagnostic so clearing one source can rebuild the OTHER
  // source's sentence with the refusal it was raised with, rather than
  // silently demoting a paused sync back to "completed with errors".
  const syncRefusals: Partial<Record<SyncErrorSource, WriteRefusalOutput | null>> = {};
  const syncSpecificMessages: Partial<Record<SyncErrorSource, LocalizedMessage | null>> = {};
  const reconnectingSince: Record<SyncErrorSource, number | null> = {
    sync: null,
    stream: null,
  };
  const transientEscalated: Record<SyncErrorSource, boolean> = {
    sync: false,
    stream: false,
  };

  function raiseSyncError(
    message: string,
    source: SyncErrorSource = 'sync',
    writeRefusal: WriteRefusalOutput | null = null,
    specificMessage: LocalizedMessage | null = null,
  ): void {
    const changed =
      message !== syncErrorDiagnostic ||
      JSON.stringify(specificMessage) !== JSON.stringify(syncSpecificMessages[source] ?? null);
    syncError = true;
    syncErrorMessage = writeRefusal
      ? syncErrorForSource(source, writeRefusal, message)
      : (specificMessage ?? syncErrorForSource(source, writeRefusal, message));
    syncErrorDiagnostic = message;
    syncErrors[source] = message;
    syncRefusals[source] = writeRefusal;
    syncSpecificMessages[source] = specificMessage;
    if (changed) showToast(syncErrorMessage);
  }

  function clearSyncError(source?: SyncErrorSource): void {
    if (!source) {
      delete syncErrors.sync;
      delete syncErrors.stream;
      delete syncRefusals.sync;
      delete syncRefusals.stream;
      delete syncSpecificMessages.sync;
      delete syncSpecificMessages.stream;
    } else {
      delete syncErrors[source];
      delete syncRefusals[source];
      delete syncSpecificMessages[source];
    }
    const remainingSource = (['stream', 'sync'] as const).find(
      (candidate) => syncErrors[candidate] !== undefined,
    );
    if (remainingSource) {
      syncError = true;
      syncErrorMessage =
        syncSpecificMessages[remainingSource] ??
        syncErrorForSource(
          remainingSource,
          syncRefusals[remainingSource] ?? null,
          syncErrors[remainingSource],
        );
      syncErrorDiagnostic = syncErrors[remainingSource] ?? '';
    } else {
      syncError = false;
      syncErrorMessage = null;
      syncErrorDiagnostic = '';
    }
  }

  function clearReconnecting(source?: SyncErrorSource): void {
    if (source) {
      reconnectingSince[source] = null;
    } else {
      reconnectingSince.sync = null;
      reconnectingSince.stream = null;
    }
    reconnecting = Object.values(reconnectingSince).some((startedAt) => startedAt !== null);
  }

  function clearFailure(source: SyncErrorSource): void {
    clearSyncError(source);
    clearReconnecting(source);
    transientEscalated[source] = false;
  }

  function reportFailure(
    message: string,
    options: {
      source: SyncErrorSource;
      class: SyncErrorClass;
      immediate?: boolean;
      writeRefusal?: WriteRefusalOutput | null;
      specificMessage?: LocalizedMessage | null;
    },
  ): void {
    const { source } = options;
    const refusal = options.writeRefusal ?? null;
    if (options.immediate || options.class === 'actionable') {
      clearReconnecting(source);
      if (options.class === 'transient') transientEscalated[source] = true;
      raiseSyncError(message, source, refusal, options.specificMessage);
      return;
    }

    if (transientEscalated[source]) {
      raiseSyncError(message, source, refusal, options.specificMessage);
      return;
    }

    if (syncErrors[source] !== undefined) {
      raiseSyncError(message, source, refusal, options.specificMessage);
      return;
    }

    const startedAt = reconnectingSince[source];
    if (startedAt === null) {
      reconnectingSince[source] = Date.now();
      reconnecting = true;
      return;
    }
    if (Date.now() - startedAt >= RECONNECTING_GRACE_MS) {
      clearReconnecting(source);
      transientEscalated[source] = true;
      raiseSyncError(message, source, refusal, options.specificMessage);
    }
  }

  function reportActionableSyncFailure(
    message: string,
    writeRefusal: WriteRefusalOutput | null = null,
    summary?: SyncSummary,
  ): void {
    reportFailure(message, {
      source: 'sync',
      class: 'actionable',
      immediate: true,
      writeRefusal,
      specificMessage: summary && !writeRefusal ? specificFileFailure(summary) : null,
    });
  }

  return {
    get syncError() {
      return syncError;
    },
    get syncErrorMessage() {
      return syncErrorMessage;
    },
    get reconnecting() {
      return reconnecting;
    },
    clearError: clearSyncError,
    clearSource: clearFailure,
    reportActionableSyncFailure,
    reportFailure,
  };
}

export function createSyncManager(deps: SyncManagerDeps): SyncManager {
  let syncStatus = $state<LocalizedMessage | null>(null);
  let syncIndicatorVisible = $state(false);
  let syncOffline = $state(false);
  let live = $state(false);
  const failureState = createSyncFailureState(deps.showToast);

  const externalChanges = createExternalChangeCoordinator({
    session: deps.session,
    notifySaved,
    showToast: deps.showToast,
    writeSuppressor,
  });
  const watcherBatch = externalChanges.watcherBatch;

  let syncCoord: SyncCoordinator | null = null;

  /** Offline explains the failure, so the source's reconnecting clock restarts
   *  rather than escalating the moment the network returns. */
  function markNoNetwork(source: SyncErrorSource): void {
    syncOffline = true;
    failureState.clearSource(source);
  }

  /** A transport failure while no real network link is up means this device
   *  is offline, not that the server is down. */
  function isNoNetworkFailure(error: unknown): boolean {
    return classifySyncError(error) === 'transient' && !networkLinkUp();
  }

  /** A failure that is not "no network" reached the network (a refusal, a
   *  timeout, an HTTP error), so error-detected offline no longer holds and must
   *  not hide it. The webview's own offline report still wins. */
  function markNetworkReached(): void {
    if (navigator.onLine) syncOffline = false;
  }

  function handleLiveState(payload: LiveStatePayload): void {
    live = payload.live;
    reportFolderOwnerRefusal(payload.message);
    // The stream fails between sync cycles; refresh the link answer for the next one.
    if (payload.message) void refreshNetworkLink();
    if (payload.message && isNoNetworkFailure(payload.message)) {
      markNoNetwork(payload.status === 'cycle-error' ? 'sync' : 'stream');
    } else if (payload.message) {
      markNetworkReached();
      const source = payload.status === 'cycle-error' ? 'sync' : 'stream';
      const message = syncErrorDedupeKey(payload.message);
      const errorClass =
        payload.status === 'reconnecting' || payload.status === 'cycle-error'
          ? classifySyncError(payload.message)
          : 'actionable';
      failureState.reportFailure(message, { source, class: errorClass });
    } else if (payload.live) {
      syncOffline = false;
      failureState.clearSource('stream');
    }
  }

  const reconcileCompletion = createSyncCompletionReconciler({
    dependencies: deps,
    externalChanges,
    writeSuppressor,
    raiseSyncError: failureState.reportActionableSyncFailure,
    clearSyncError: () => {
      failureState.clearSource('sync');
    },
    getSyncStartEditVersion: (trigger) =>
      trigger === undefined
        ? (syncCoord?.getLiveSyncStartEditVersion() ?? 0)
        : (syncCoord?.getSyncStartEditVersion() ?? 0),
    setCompletionStatus: (message, durationMs) =>
      syncCoord?.setStatusWithTimeout(message, durationMs),
    setSyncStatusMessage: (message) => (syncStatus = message),
  });

  /**
   * Every completed cycle, refused or not, records what the server said about
   * its writes before the completion queue runs. Synchronously, because the
   * banner in Settings reads it and the reconciliation behind it is serialized
   * and may not have started yet — and because a cycle that was NOT refused is
   * what clears the banner (`hostedWriteRefusal`).
   */
  function handleSyncComplete(summary: SyncSummary, trigger?: SyncTrigger): Promise<void> {
    syncOffline = false;
    recordWriteRefusal(summary.writeRefusal);
    return reconcileCompletion(summary, trigger);
  }

  function start(): () => void {
    syncCoord = createSyncCoordinator(
      {
        watcherBatch,
        getEditVersion: () => deps.session.editVersion,
        isSavePending: () => deps.session.savePending,
        isComposing: () => deps.session.composing,
        getLastEditTime: () => deps.session.lastEditTime,
      },
      {
        onStatusMessage: (message) => (syncStatus = message),
        onIndicatorChange: (visible) => {
          syncIndicatorVisible = visible;
        },
      },
    );
    const coord = syncCoord;
    startAutoSync({
      onSyncComplete: (summary, trigger) => void handleSyncComplete(summary, trigger),
      onSyncError: (err, trigger) => {
        reportFolderOwnerRefusal(err);
        // No network is not a failure to wait out or escalate: the status bar
        // says offline, and the next cycle that gets through clears it.
        // Sync now still reports it, because the person asked.
        if (isNoNetworkFailure(err)) {
          if (trigger !== 'manual') return markNoNetwork('sync');
          syncOffline = true;
        } else {
          markNetworkReached();
        }
        failureState.reportFailure(syncErrorDedupeKey(err), {
          source: 'sync',
          class: classifySyncError(err),
          immediate: trigger === 'manual',
        });
        console.warn('Auto-sync error:', err);
      },
      flushPendingSave: deps.session.flushSave,
      shouldDeferSync: coord.shouldDeferSync,
      onOfflineChange: (offline) => {
        syncOffline = offline;
      },
      onSyncStateChange: coord.onSyncStateChange,
    });

    let liveUnlisteners: Array<() => void> = [];
    if (isTauri) {
      void listen('sync:live-synced', (e) => {
        // The live epoch advances only at completion arrival: any Rust-emitted
        // cycle-start (or connect) signal reaches this webview asynchronously,
        // so an edit racing that dispatch could be captured as pre-cycle and
        // adopted over. Capturing here — synchronously, after this completion
        // has snapshotted the previous epoch, before its async processing —
        // keeps the epoch never meaningfully newer than the next cycle's true
        // start; edits between cycles (or while offline) are over-protected
        // instead: the draft wins, which is the safe direction.
        const completion = handleSyncComplete(e.payload as SyncSummary);
        coord.captureLiveSyncStartEditVersion();
        void completion;
      }).then((un) => liveUnlisteners.push(un));
      void listen<LiveStatePayload>('sync:live-state', (e) => handleLiveState(e.payload)).then(
        (un) => liveUnlisteners.push(un),
      );
    }

    return () => {
      stopAutoSync();
      for (const un of liveUnlisteners) un();
      liveUnlisteners = [];
      externalChanges.stop();
      syncCoord?.destroy();
    };
  }

  return {
    get syncStatusMessage() {
      return syncStatus ? resolveLocalizedMessage(syncStatus) : '';
    },
    get syncIndicatorVisible() {
      return syncIndicatorVisible;
    },
    get syncOffline() {
      return syncOffline;
    },
    get syncError() {
      return failureState.syncError;
    },
    get syncErrorMessage() {
      return failureState.syncErrorMessage
        ? resolveLocalizedMessage(failureState.syncErrorMessage)
        : '';
    },
    get reconnecting() {
      return failureState.reconnecting;
    },
    get live() {
      return live;
    },

    enqueueFileChange: (event: FileChangeEvent) => watcherBatch.enqueue(event),
    handleEditorFocusChange: externalChanges.handleEditorFocusChange,
    handleEditorCompositionEnd: externalChanges.handleCompositionEnd,
    notifySaved,
    clearSyncError: failureState.clearError,

    start,
    handleSyncComplete,
    handleFileChange: externalChanges.handleFileChange,
    handleLiveState,
  };
}
