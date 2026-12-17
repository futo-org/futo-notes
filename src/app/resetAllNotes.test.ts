// @vitest-environment jsdom
// Regression: Full reset while connected pushed REAL deletions to the sync
// server (settings.md "Full reset", 2026-07-02 QA).
//
// deleteAllNotes() used to pause→wipe→resume: `resumeSync()` re-armed the
// still-authenticated in-memory session before the caller's
// `window.location.reload()` landed, and in that window the resumed sync/live
// loop diffed the emptied vault against the persisted object map and pushed
// tombstones for every object — propagating as real deletions to every other
// device on the account. The spec requires the reset to run with live sync
// paused AND the connection + stored password dropped so a racing sync cannot
// resurrect (or tombstone) files; the next launch stays LOCAL.
import { beforeEach, describe, it, expect, vi } from 'vitest';

vi.mock('$lib/platform');
const resetVault = vi.hoisted(() => vi.fn());
const checkReset = vi.hoisted(() => vi.fn());
vi.mock('$lib/localNoteStore', () => ({
  getLocalNoteStoreSync: vi.fn(() => ({ reset: resetVault, checkReset })),
  DEFAULT_NOTE_SORT_ORDER: { key: 'lastModified', direction: 'descending' },
}));
vi.mock('$features/sync/autoSync', () => ({
  pauseSync: vi.fn(),
  resumeSync: vi.fn(),
  waitForSyncIdle: vi.fn(),
}));
vi.mock('$features/sync/syncServiceE2ee', () => ({
  stopLiveSync: vi.fn(),
  disconnectE2ee: vi.fn(),
}));
vi.mock('$lib/platform/license', () => ({ clearLicense: vi.fn() }));

import { deleteAllNotes } from '$features/notes/notes.svelte';
import { resetAllNotes } from './resetAllNotes';
import { pauseSync, resumeSync, waitForSyncIdle } from '$features/sync/autoSync';
import { disconnectE2ee, stopLiveSync } from '$features/sync/syncServiceE2ee';
import { clearLicense } from '$lib/platform/license';

/** First invocation order of a mock, for cross-mock sequencing assertions. */
function callOrder(fn: unknown): number {
  const order = (fn as ReturnType<typeof vi.fn>).mock.invocationCallOrder[0];
  expect(order, 'expected mock to have been called').toBeDefined();
  return order;
}

describe('deleteAllNotes (Full reset) durably kills the sync session', () => {
  beforeEach(() => resetVault.mockReset());

  it('drops the connection + stored password BEFORE wiping the vault', async () => {
    await deleteAllNotes();

    expect(disconnectE2ee).toHaveBeenCalledTimes(1);
    expect(resetVault).toHaveBeenCalledTimes(1);
    // Disconnect first: once the vault is empty, any authenticated session
    // that wakes up would push tombstones for every object.
    expect(callOrder(disconnectE2ee)).toBeLessThan(callOrder(resetVault));
  });

  it('pauses and drains in-flight sync before disconnecting', async () => {
    await deleteAllNotes();

    expect(callOrder(pauseSync)).toBeLessThan(callOrder(disconnectE2ee));
    expect(callOrder(waitForSyncIdle)).toBeLessThan(callOrder(disconnectE2ee));
  });

  it('never re-arms sync while the session is still connected (resume only after disconnect)', async () => {
    await deleteAllNotes();

    expect(resumeSync).toHaveBeenCalledTimes(1);
    expect(callOrder(resumeSync)).toBeGreaterThan(callOrder(disconnectE2ee));
  });

  it('a failed wipe still propagates AND un-pauses sync (reset failure must not leave sync dead)', async () => {
    resetVault.mockRejectedValueOnce(new Error('disk full'));

    await expect(deleteAllNotes()).rejects.toThrow('disk full');
    // The session was already disconnected before the wipe attempt, so
    // un-pausing here cannot push anything; it just keeps the sync layer
    // usable if the user reconnects without restarting.
    expect(resumeSync).toHaveBeenCalledTimes(1);
  });

  it('a failed disconnect aborts the reset without touching the vault', async () => {
    vi.mocked(disconnectE2ee).mockRejectedValueOnce(new Error('state write failed'));

    await expect(deleteAllNotes()).rejects.toThrow('state write failed');
    // Still connected → must NOT empty the vault (that is exactly the state
    // that produced the mass-tombstone push). Sync is un-paused so the
    // still-connected session keeps working normally.
    expect(resetVault).not.toHaveBeenCalled();
    expect(resumeSync).toHaveBeenCalledTimes(1);
  });
});

// A dev build's reset of a folder a production install owns was refused only
// inside the wipe, last: sync had already been paused, disconnected and its
// password dropped, and the disconnect had deleted sync state from the refused
// folder (2.0.8 QA, ledger D7). The owner rule is asked before any of that.
describe('a Full reset this build may not run', () => {
  const refusal = { kind: 'refused', reason: "FUTO Notes won't open that folder" };

  it('asks the owner rule before it pauses sync', async () => {
    await deleteAllNotes();

    expect(callOrder(checkReset)).toBeLessThan(callOrder(pauseSync));
  });

  it('changes nothing when refused: sync stays connected, credentials and license stay', async () => {
    checkReset.mockRejectedValueOnce(refusal);

    await expect(deleteAllNotes()).rejects.toBe(refusal);
    expect(pauseSync).not.toHaveBeenCalled();
    expect(stopLiveSync).not.toHaveBeenCalled();
    expect(waitForSyncIdle).not.toHaveBeenCalled();
    expect(disconnectE2ee).not.toHaveBeenCalled();
    expect(clearLicense).not.toHaveBeenCalled();
    expect(resetVault).not.toHaveBeenCalled();
    expect(resumeSync).not.toHaveBeenCalled();
  });
});

// A folder can become a production install's after the check passed: the wipe
// still refuses it, but sync was already stopped and its password dropped, so
// the "nothing was removed" refusal message would be false. It is a failure.
describe('a refusal at the wipe, after the check passed', () => {
  it('rejects as a plain failure, not a refusal', async () => {
    resetVault.mockRejectedValueOnce({ kind: 'refused', reason: 'production install' });

    await expect(deleteAllNotes()).rejects.toEqual({
      kind: 'failed',
      reason: 'production install',
    });
    expect(disconnectE2ee).toHaveBeenCalledTimes(1);
  });
});

// A reset reloaded with the open note still in the URL (`#/note/<id>`), and the
// reloaded shell opened that id and wrote it back as an empty note: after a
// finished reset beside the reseeded Welcome, after a failed one in place of
// the note it had just removed (issue #32).
describe('the reload after a Full reset', () => {
  beforeEach(() => resetVault.mockReset());

  it('leaves no note in the URL', async () => {
    window.location.hash = '#/note/another note';

    await resetAllNotes();

    expect(window.location.hash).toBe('');
  });
});
