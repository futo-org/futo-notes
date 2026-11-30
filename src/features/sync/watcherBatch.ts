import type { FileChangeEvent } from '$lib/platform/types';
import type { WriteSuppressor } from '$lib/platform/writeSuppression';
import { reportExternalChangeFailure } from './externalChangeFailure';

export interface WatcherBatchOptions {
  onEvent: (event: FileChangeEvent) => Promise<void>;
  onBulkRefresh: (events: FileChangeEvent[]) => Promise<void>;
  suppressor: WriteSuppressor;
  getFileHash?: (filename: string) => string | undefined;
  computeFileHash?: (filename: string) => Promise<string | undefined>;
  isDrainExempt?: (event: FileChangeEvent) => boolean;
}

export interface WatcherBatch {
  enqueue(event: FileChangeEvent): void;
  drainPostSync(): void;
  setSyncActive(active: boolean): void;
  destroy(): void;
}

const RENAME_DETECT_WINDOW_MS = 500;

// Nothing awaits a batch, so a handler's failure stops here and the rest of the
// batch still runs (crash #1845).
async function runHandler(handler: () => Promise<void>): Promise<void> {
  try {
    await handler();
  } catch (error) {
    reportExternalChangeFailure(error);
  }
}

export function createWatcherBatch(options: WatcherBatchOptions): WatcherBatch {
  const { onEvent, onBulkRefresh, suppressor, getFileHash, computeFileHash, isDrainExempt } =
    options;

  let syncActive = false;
  let pendingWatcherEvents: FileChangeEvent[] = [];
  let watcherHandlerQueue: FileChangeEvent[] = [];
  let watcherBatchTimer: number | null = null;
  let postSyncBatchTimer: number | null = null;
  let watcherHandlerInFlight = false;

  const pendingDeletes: Map<string, { hash: string; timer: number }> = new Map();

  function enqueue(event: FileChangeEvent): void {
    if (syncActive) {
      pendingWatcherEvents.push(event);
      return;
    }

    if (
      event.type === 'unlink' &&
      event.filename.endsWith('.md') &&
      getFileHash &&
      computeFileHash
    ) {
      const hash = getFileHash(event.filename);
      if (hash) {
        const timer = window.setTimeout(() => {
          pendingDeletes.delete(event.filename);
          pushToQueue(event);
        }, RENAME_DETECT_WINDOW_MS);
        pendingDeletes.set(event.filename, { hash, timer });
        return;
      }
    }

    if (
      event.type === 'add' &&
      event.filename.endsWith('.md') &&
      computeFileHash &&
      pendingDeletes.size > 0
    ) {
      void (async () => {
        const newHash = await computeFileHash(event.filename);
        if (newHash) {
          for (const [deletedFilename, pending] of pendingDeletes) {
            if (pending.hash === newHash) {
              clearTimeout(pending.timer);
              pendingDeletes.delete(deletedFilename);
              pushToQueue({ type: 'unlink', filename: deletedFilename });
              pushToQueue(event);
              return;
            }
          }
        }
        pushToQueue(event);
      })();
      return;
    }

    pushToQueue(event);
  }

  function pushToQueue(event: FileChangeEvent): void {
    watcherHandlerQueue.push(event);
    if (watcherBatchTimer === null) {
      watcherBatchTimer = window.setTimeout(() => {
        watcherBatchTimer = null;
        void processWatcherBatch();
      }, 50);
    }
  }

  async function processWatcherBatch(): Promise<void> {
    if (watcherHandlerInFlight) return;
    watcherHandlerInFlight = true;
    try {
      while (watcherHandlerQueue.length > 0) {
        const batch = watcherHandlerQueue.splice(0);
        const seenOrdinaryFilenames = new Set<string>();
        const events: FileChangeEvent[] = [];
        for (let index = batch.length - 1; index >= 0; index -= 1) {
          const event = batch[index];
          if (event.type !== 'rename') {
            if (seenOrdinaryFilenames.has(event.filename)) continue;
            seenOrdinaryFilenames.add(event.filename);
          }
          events.push(event);
        }
        events.reverse();

        if (events.length > 10) {
          await runHandler(() => onBulkRefresh(events));
        } else {
          for (const ev of events) {
            await runHandler(() => onEvent(ev));
          }
        }
      }
    } finally {
      watcherHandlerInFlight = false;
    }
  }

  function drainPostSync(): void {
    if (postSyncBatchTimer !== null) clearTimeout(postSyncBatchTimer);
    postSyncBatchTimer = window.setTimeout(async () => {
      postSyncBatchTimer = null;
      const unhandled = pendingWatcherEvents.filter(
        (ev) => isDrainExempt?.(ev) || !suppressor.isRecentSyncWrite(ev.filename),
      );
      pendingWatcherEvents = [];
      if (unhandled.length > 0) {
        await runHandler(() => onBulkRefresh(unhandled));
      }
    }, 500);
  }

  function setSyncActive(active: boolean): void {
    syncActive = active;
  }

  function destroy(): void {
    if (watcherBatchTimer !== null) {
      clearTimeout(watcherBatchTimer);
      watcherBatchTimer = null;
    }
    if (postSyncBatchTimer !== null) {
      clearTimeout(postSyncBatchTimer);
      postSyncBatchTimer = null;
    }
    for (const pending of pendingDeletes.values()) {
      clearTimeout(pending.timer);
    }
    pendingDeletes.clear();
    pendingWatcherEvents = [];
    watcherHandlerQueue = [];
  }

  return { enqueue, drainPostSync, setSyncActive, destroy };
}
