// @vitest-environment jsdom

import fs from 'node:fs';
import path from 'node:path';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$lib/platform');
vi.mock('./crashHandler', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./crashHandler')>()),
  flushCrashQueue: vi.fn(),
}));
const preferences = { crashReporting: { enabled: true, alwaysSend: false } };
vi.mock('$shared/state/appState', () => ({
  getCachedPreferences: () => preferences,
  savePreferences: vi.fn(async () => true),
}));

import { testFS } from '$lib/platform';
import { _setLocalNoteStoreForTest } from '$lib/localNoteStore';
import { fakeStore } from '$features/notes/__test__/notesContractFixtures';
import { createCrashReporting } from './createCrashReporting.svelte';

const crashlogs = () => path.join(testFS.root, '.crashlogs');

function plantReport(filename: string, error: string): string {
  const reportJson = JSON.stringify({ error, route: '/note/secret plan', type: 'js_error' });
  fs.mkdirSync(crashlogs(), { recursive: true });
  fs.writeFileSync(path.join(crashlogs(), filename), reportJson);
  return reportJson;
}

// The rule itself is Rust's (crash_report_scrub); this fake proves only that
// its output, and nothing else, reaches the dialog and the collector.
const SCRUBBED = {
  error: 'cannot read <vault>/<note>.md',
  route: '/note/<note>',
  type: 'js_error',
};

describe('pending crash reports are scrubbed where they are read', () => {
  const fetchMock = vi.fn(async (_url: string, _init: RequestInit) => new Response(null));
  const showToast = vi.fn();
  let scrubbable: string;
  let unresolvable: string;

  beforeEach(() => {
    testFS._reset();
    vi.clearAllMocks();
    vi.stubEnv('DEV', false);
    vi.stubGlobal('fetch', fetchMock);
    preferences.crashReporting.alwaysSend = false;
    scrubbable = plantReport('crash-1.json', `cannot read ${testFS.root}/secret plan.md`);
    plantReport('crash-2.json', 'not scrubbable');
    unresolvable = plantReport('crash-3.json', 'vault unresolvable');
    _setLocalNoteStoreForTest(
      fakeStore({
        scrubCrashReport: vi.fn(async (_filename: string, reportJson: string) => {
          if (reportJson === unresolvable) throw new Error('vault root is unavailable');
          return reportJson === scrubbable ? JSON.stringify(SCRUBBED) : null;
        }),
      }),
    );
  });

  afterAll(() => {
    _setLocalNoteStoreForTest(null);
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
    testFS._cleanup();
  });

  const sentBodies = () => fetchMock.mock.calls.map(([, init]) => JSON.parse(String(init.body)));

  it('shows and sends only the scrubbed report, and keeps the skipped files', async () => {
    const crashReporting = createCrashReporting(showToast);
    await crashReporting.initialize();

    expect(crashReporting.dialogOpen).toBe(true);
    expect(crashReporting.reports).toEqual([SCRUBBED]);

    await crashReporting.resolve({
      action: 'send',
      alwaysSend: false,
      userDescription: 'opened secret plan',
    });

    expect(sentBodies()).toEqual([
      { crashes: [{ ...SCRUBBED, user_description: 'opened secret plan' }] },
    ]);
    expect(fs.readdirSync(crashlogs()).sort()).toEqual(['crash-2.json', 'crash-3.json']);
    expect(showToast).toHaveBeenCalledWith({
      path: 'crashReporting.sentCount',
      arguments: { count: 1 },
    });
  });

  it('sends automatically only the scrubbed report', async () => {
    preferences.crashReporting.alwaysSend = true;

    await createCrashReporting(showToast).initialize();

    expect(sentBodies()).toEqual([{ crashes: [SCRUBBED] }]);
    expect(fs.readdirSync(crashlogs()).sort()).toEqual(['crash-2.json', 'crash-3.json']);
  });
});
