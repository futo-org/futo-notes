import { describe, expect, it, vi, beforeEach } from 'vitest';
import { readFileSync } from 'node:fs';

const appStateMock = vi.hoisted(() => ({ state: {} as Record<string, unknown> }));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(() => Promise.resolve({ token: 't', userId: 'u', collectionId: 'c' })),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));
vi.mock('$shared/state/appState', () => ({
  clearLegacyE2eePassword: vi.fn(),
  clearLegacyE2eeAuthToken: vi.fn(),
  commitLegacySyncStateScrub: vi.fn(() => Promise.resolve(true)),
  getAppState: vi.fn(() => appStateMock.state),
  getLegacyE2eePassword: vi.fn(() => undefined),
  getLegacyE2eeAuthToken: vi.fn(() => undefined),
  getLegacySyncState: vi.fn(() => undefined),
  loadAppState: vi.fn(() => Promise.resolve()),
  saveAppState: vi.fn((state: Record<string, unknown>) => {
    appStateMock.state = state;
    return Promise.resolve();
  }),
  // Same merge-into-mock-state shape as the real `updateAppState` (partial
  // update over whatever `getAppState()` currently holds), so a test can
  // assert on `appStateMock.state` after either helper runs.
  updateAppState: vi.fn((updates: Record<string, unknown>) => {
    appStateMock.state = { ...appStateMock.state, ...updates };
    return Promise.resolve();
  }),
}));

import { invoke } from '@tauri-apps/api/core';
import { getAppState, saveAppState, updateAppState } from '$shared/state/appState';
import {
  classifyOpenNote,
  validateSyncServerUrl,
  connectE2ee,
  disconnectE2ee,
  forgetHostedE2ee,
  isRecoverableSessionError,
  reauthenticateE2ee,
  syncE2eeAuto,
  syncStopReason,
  withSelfHostedSession,
} from './syncServiceE2ee';
import { sessionState } from './syncSessionState';

const mockInvoke = vi.mocked(invoke);
const mockSaveAppState = vi.mocked(saveAppState);
const mockUpdateAppState = vi.mocked(updateAppState);

const serverUrlFixture = JSON.parse(
  readFileSync(new URL('../../../tests/conformance/server-url.json', import.meta.url), 'utf8'),
) as { op: string; cases: { input: string; expected: string | null }[] };

it('sends editor facts to the disk-gathering open-note command', async () => {
  mockInvoke.mockResolvedValueOnce({ kind: 'leave' });
  const facts = {
    id: 'Note',
    base: 'base',
    draft: 'draft',
    renamedTo: null,
    editorFocused: true,
    editedDuringCycle: true,
  };

  await expect(classifyOpenNote(facts)).resolves.toEqual({ kind: 'leave' });
  expect(mockInvoke).toHaveBeenCalledExactlyOnceWith('e2ee_classify_open_note', { facts });
});

describe('validateSyncServerUrl — conformance fixture (tests/conformance/server-url.json)', () => {
  for (const c of serverUrlFixture.cases) {
    const verb = c.expected === null ? 'accepts' : 'rejects';
    it(`${verb} ${JSON.stringify(c.input)}`, () => {
      expect(validateSyncServerUrl(c.input)).toBe(c.expected);
    });
  }
});

describe('connectE2ee normalizes the server URL (sync.md)', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue({ token: 't', userId: 'u', collectionId: 'c' });
    appStateMock.state = {};
    mockSaveAppState.mockClear();
  });

  it('trims surrounding whitespace before connecting AND persisting', async () => {
    await connectE2ee('  https://notes.example.com  ', 'pw');

    const connectArgs = mockInvoke.mock.calls.find((c) => c[0] === 'e2ee_connect');
    expect(connectArgs).toBeDefined();
    expect((connectArgs![1] as { input: { serverUrl: string } }).input.serverUrl).toBe(
      'https://notes.example.com',
    );

    const savedState = mockSaveAppState.mock.calls.at(-1)![0] as { e2eeServerUrl: string };
    expect(savedState.e2eeServerUrl).toBe('https://notes.example.com');
  });

  it('rejects a schemeless URL before invoking the connect command', async () => {
    await expect(connectE2ee('notes.example.com', 'pw')).rejects.toThrow(
      /Add http:\/\/ or https:\/\//,
    );
    expect(mockInvoke).not.toHaveBeenCalled();
  });
});

describe('expired-session recovery', () => {
  const configured = {
    e2eeServerUrl: 'https://notes.example.com',
    e2eeUserId: 'user-1',
    e2eeCollectionId: 'collection-1',
  } as ReturnType<typeof getAppState>;

  beforeEach(() => {
    mockInvoke.mockReset();
    appStateMock.state = configured;
    mockSaveAppState.mockClear();
  });

  it('recognizes both Rust and legacy-webview 401 strings', () => {
    expect(isRecoverableSessionError('HTTP 401: {"code":"invalid_session"}')).toBe(true);
    expect(isRecoverableSessionError(new Error('401 Unauthorized'))).toBe(true);
    expect(isRecoverableSessionError('auth: session expired or invalid')).toBe(true);
    expect(isRecoverableSessionError('collection-gone: HTTP 404')).toBe(true);
    expect(isRecoverableSessionError('HTTP 500: nope')).toBe(false);
  });

  it('names the hosted refusals only the person can end, and nothing else', () => {
    // The `SyncErrorKind` messages in crates/futo-notes-sync/src/sync/outcome.rs.
    expect(syncStopReason(new Error('this account is scheduled for deletion'))).toEqual({
      path: 'sync.errors.accountPendingDeletion',
    });
    expect(syncStopReason('choose a storage region first')).toEqual({
      path: 'sync.hosted.errors.noRegion',
    });
    expect(syncStopReason('signed out of FUTO; sign in again')).toEqual({
      path: 'sync.hosted.errors.signInAgain',
    });
    expect(syncStopReason('HTTP 500: nope')).toBeNull();
    expect(syncStopReason('read: event stream closed')).toBeNull();

    // A 401 ends a hosted session, which has no password to sign in again
    // with; a password session heals it instead.
    const hosted = sessionState.hostedSavedVault;
    try {
      sessionState.hostedSavedVault = false;
      expect(syncStopReason('HTTP 401: session expired or invalid')).toBeNull();
      sessionState.hostedSavedVault = true;
      expect(syncStopReason('HTTP 401: session expired or invalid')).toEqual({
        path: 'sync.hosted.errors.signInAgain',
      });
    } finally {
      sessionState.hostedSavedVault = hosted;
    }
  });

  it('re-authenticates without disconnecting or deleting the sync state', async () => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'e2ee_connect') {
        return { token: 'fresh-token', userId: 'user-1', collectionId: 'collection-1' };
      }
      return undefined;
    });

    await reauthenticateE2ee('saved-password');

    expect(mockInvoke.mock.calls.map(([command]) => command)).toEqual([
      'e2ee_stop_live',
      'e2ee_connect',
      'e2ee_password_set',
      'e2ee_session_token_set',
    ]);
    expect(mockInvoke).not.toHaveBeenCalledWith('e2ee_disconnect');
    expect(mockSaveAppState).toHaveBeenCalledWith(
      expect.objectContaining({
        e2eeCollectionId: 'collection-1',
      }),
    );
    expect(JSON.stringify(mockSaveAppState.mock.calls)).not.toContain('fresh-token');
    expect(JSON.stringify(mockSaveAppState.mock.calls)).not.toContain('saved-password');
  });

  it('retries an active sync once with a fresh token after HTTP 401', async () => {
    await connectE2ee(configured.e2eeServerUrl!, 'saved-password');
    mockInvoke.mockReset();
    let syncRuns = 0;
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'e2ee_status') return { connected: true };
      if (command === 'e2ee_sync_run') {
        syncRuns += 1;
        if (syncRuns === 1) throw 'HTTP 401: {"code":"invalid_session"}';
        return { uploaded: 0, downloaded: 0, deleted: 0, conflicts: 0 };
      }
      if (command === 'e2ee_connect') {
        return { token: 'fresh-token', userId: 'user-1', collectionId: 'collection-1' };
      }
      return undefined;
    });

    await expect(syncE2eeAuto()).resolves.toMatchObject({ uploaded: 0 });
    expect(syncRuns).toBe(2);
    expect(mockInvoke.mock.calls.map(([command]) => command)).toContain('e2ee_connect');
    expect(mockInvoke.mock.calls.map(([command]) => command)).not.toContain('e2ee_disconnect');
  });

  it('re-authenticates after a cold resume finds an expired token', async () => {
    await connectE2ee(configured.e2eeServerUrl!, 'saved-password');
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'e2ee_status') return { connected: false };
      if (command === 'e2ee_resume') throw 'HTTP 401: {"code":"invalid_session"}';
      if (command === 'e2ee_connect') {
        return { token: 'fresh-token', userId: 'user-1', collectionId: 'collection-1' };
      }
      if (command === 'e2ee_sync_run') {
        return { uploaded: 0, downloaded: 0, deleted: 0, conflicts: 0 };
      }
      return undefined;
    });

    await expect(syncE2eeAuto()).resolves.toMatchObject({ downloaded: 0 });
    expect(mockInvoke.mock.calls.map(([command]) => command)).toEqual([
      'e2ee_status',
      'e2ee_resume',
      'e2ee_stop_live',
      'e2ee_connect',
      'e2ee_password_set',
      'e2ee_session_token_set',
      'e2ee_sync_run',
    ]);
  });
});

describe('a session call over an expired password session (agent pairing)', () => {
  const lost = (error: unknown) => (error as { kind?: string }).kind === 'accessRemoved';

  beforeEach(async () => {
    appStateMock.state = {
      e2eeServerUrl: 'https://notes.example.com',
      e2eeUserId: 'user-1',
      e2eeCollectionId: 'collection-1',
    };
    mockInvoke.mockReset();
    mockInvoke.mockImplementation(async (command) =>
      command === 'e2ee_connect'
        ? { token: 'fresh-token', userId: 'user-1', collectionId: 'collection-1' }
        : command === 'e2ee_status'
          ? { connected: true }
          : undefined,
    );
    await connectE2ee('https://notes.example.com', 'saved-password');
    mockInvoke.mockClear();
  });

  it('signs in again with the stored password and retries exactly once', async () => {
    const call = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce({ kind: 'accessRemoved' })
      .mockResolvedValueOnce('invite');

    await expect(withSelfHostedSession(call, lost)).resolves.toBe('invite');
    expect(call).toHaveBeenCalledTimes(2);
    const commands = mockInvoke.mock.calls.map(([command]) => command);
    expect(commands).toContain('e2ee_connect');
    expect(commands).not.toContain('e2ee_disconnect');
  });

  it('a second refusal is the answer, and other failures are not retried', async () => {
    const refused = vi.fn(() => Promise.reject({ kind: 'accessRemoved' }));
    await expect(withSelfHostedSession(refused, lost)).rejects.toEqual({ kind: 'accessRemoved' });
    expect(refused).toHaveBeenCalledTimes(2);

    mockInvoke.mockClear();
    const offline = vi.fn(() => Promise.reject({ kind: 'network', reason: 'offline' }));
    await expect(withSelfHostedSession(offline, lost)).rejects.toMatchObject({ kind: 'network' });
    expect(offline).toHaveBeenCalledTimes(1);
    expect(mockInvoke.mock.calls.map(([command]) => command)).not.toContain('e2ee_connect');
  });

  it('never signs in again over a hosted session, whatever the refusal', async () => {
    sessionState.hostedSavedVault = true;
    try {
      const refused = vi.fn(() => Promise.reject({ kind: 'accessRemoved' }));
      await expect(withSelfHostedSession(refused, lost)).rejects.toEqual({ kind: 'accessRemoved' });
      expect(refused).toHaveBeenCalledTimes(1);
    } finally {
      sessionState.hostedSavedVault = false;
    }
  });
});

// C6: a disconnected or signed-out vault must not go on claiming a stale
// "last synced" time (Settings reads it from `getCachedPreferences().sync.
// lastSyncedAt`, backed by this same `lastSyncedAt` field).
describe('disconnect and hosted sign-out clear lastSyncedAt', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(undefined);
    appStateMock.state = { lastSyncedAt: 1_700_000_000_000 };
    mockSaveAppState.mockClear();
    mockUpdateAppState.mockClear();
  });

  it('self-hosted disconnectE2ee clears it', async () => {
    await disconnectE2ee();

    expect(mockUpdateAppState).toHaveBeenCalledWith({ lastSyncedAt: null });
    expect((appStateMock.state as { lastSyncedAt: number | null }).lastSyncedAt).toBeNull();
  });

  it('hosted forgetHostedE2ee clears it', async () => {
    await forgetHostedE2ee();

    expect(mockUpdateAppState).toHaveBeenCalledWith({ lastSyncedAt: null });
    expect((appStateMock.state as { lastSyncedAt: number | null }).lastSyncedAt).toBeNull();
  });
});
