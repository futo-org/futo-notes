// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount, type ComponentProps } from 'svelte';

const savePreferences = vi.fn();
vi.mock('$shared/state/appState', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$shared/state/appState')>()),
  savePreferences: (...args: unknown[]) => savePreferences(...args),
}));

const showGlobalToast = vi.fn();
vi.mock('$shared/notifications/toastBus.svelte', () => ({
  showGlobalToast: (...args: unknown[]) => showGlobalToast(...args),
}));

vi.mock('$features/system/theme', () => ({ applyThemePreference: vi.fn() }));
vi.mock('$shared/dialogs/confirmDialog', () => ({ confirmDialog: vi.fn(async () => true) }));

// The hosted recovery-key screen: Settings cannot close until the key is saved.
let onRecoveryKeyScreen = false;
vi.mock('$features/sync/hostedSyncEnabled', () => ({
  hostedSyncEnabled: () => onRecoveryKeyScreen,
}));
vi.mock('./createHostedSyncSettings.svelte', async (importOriginal) => {
  const { createHostedSyncSettings } =
    await importOriginal<typeof import('./createHostedSyncSettings.svelte')>();
  return {
    createHostedSyncSettings: () => {
      const hosted = createHostedSyncSettings();
      hosted.screen = 'recoveryKey';
      hosted.load = async () => {};
      return hosted;
    },
  };
});

// A sync connection in progress: Settings cannot close until it ends.
let syncConnecting = false;
vi.mock('./createSyncSettings.svelte', async (importOriginal) => {
  const { createSyncSettings } =
    await importOriginal<typeof import('./createSyncSettings.svelte')>();
  return {
    createSyncSettings: () =>
      Object.defineProperty(createSyncSettings(), 'connecting', { get: () => syncConnecting }),
  };
});

import { runPuppetCommand } from '$app/puppet/puppetInspector';

import SettingsScreen from './SettingsScreen.svelte';

let target: HTMLDivElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  vi.clearAllMocks();
  onRecoveryKeyScreen = false;
  syncConnecting = false;
  target = document.createElement('div');
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

// Settings portals to <body> (the shared Modal), so queries go to `document`,
// not `target`.
function mountSettings(props: Partial<ComponentProps<typeof SettingsScreen>> = {}): void {
  app = mount(SettingsScreen, {
    target,
    props: {
      onclose: vi.fn(),
      backgroundSyncError: false,
      backgroundSyncErrorMessage: '',
      syncReconnecting: false,
      onsimulatesync: vi.fn(),
      onreset: vi.fn(),
      onfailedresetdismiss: vi.fn(),
      ...props,
    },
  });
  flushSync();
}

// Crash #1788: a vault the app cannot write to used to reach the user as a crash
// report; the toggle now says the change was not saved.
describe('SettingsScreen when a preference cannot be saved', () => {
  it('tells the user', async () => {
    savePreferences.mockResolvedValue(false);
    mountSettings();

    const dark = [...document.querySelectorAll<HTMLButtonElement>('.settings-segment')].find(
      (button) => button.textContent === 'Dark',
    );
    dark!.click();
    await vi.waitFor(() =>
      expect(showGlobalToast).toHaveBeenCalledWith({ path: 'settings.saveFailed' }),
    );
  });
});

describe('SettingsScreen dialog', () => {
  it('is named by its own heading', () => {
    mountSettings();

    const dialog = document.querySelector('[role="dialog"]')!;
    const heading = document.getElementById(dialog.getAttribute('aria-labelledby')!);
    expect(heading?.textContent).toBe('Settings');
  });

  // Settings registered its verbs in a modal scope of its own, outside the Modal's, so the
  // Modal hid them: `actions` offered DismissDialog and the sections' verbs, not these.
  it('offers its own verbs while it is up', () => {
    mountSettings();

    const actions = runPuppetCommand('actions', {}).body as { actions: Array<{ name: string }> };
    expect(actions.actions.map((action) => action.name)).toEqual(
      expect.arrayContaining(['CloseSettings', 'SetNotesDirectory', 'ResetNotesDirectory']),
    );
  });
});

// Issue #32: a reset that failed partway leaves tabs, the open editor and every
// cache on notes that may be gone, so leaving its message reloads the app, as a
// finished reset does (AGENTS.md M4).
describe('SettingsScreen after a full reset failed', () => {
  // `local_notes_reset`'s rejection when the reset removed what it could.
  const failure = { kind: 'incomplete', notesLeft: 3, reason: 'Permission denied' };

  async function failFullReset(
    props: Partial<ComponentProps<typeof SettingsScreen>> = {},
  ): Promise<HTMLButtonElement> {
    mountSettings({ onreset: vi.fn().mockRejectedValue(failure), ...props });
    document.querySelector<HTMLButtonElement>('.settings-btn-danger')!.click();
    return vi.waitFor(() => {
      const button = failureDialog()?.querySelector<HTMLButtonElement>('.modal-btn-primary');
      expect(button).toBeTruthy();
      return button!;
    });
  }

  function failureDialog(): HTMLElement | undefined {
    return [...document.querySelectorAll<HTMLElement>('[role="dialog"]')].find(
      (dialog) => dialog.querySelector('.settings-failure-detail') !== null,
    );
  }

  it('counts the notes left and says what to do', async () => {
    await failFullReset();

    expect(failureDialog()!.querySelector('.modal-title')!.textContent).toBe(
      "Full reset didn't finish",
    );
    const details = [...failureDialog()!.querySelectorAll('.settings-failure-detail')].map(
      (paragraph) => paragraph.textContent,
    );
    expect(details).toHaveLength(3);
    expect(details[0]).toBe("3 notes couldn't be deleted. They're still in your notes.");
    expect(details[2]).toMatch(/then run Full reset again\.$/);
  });

  it('names no number when a folder left could not be read', async () => {
    await failFullReset({
      onreset: vi.fn().mockRejectedValue({ ...failure, notesLeft: null }),
    });

    expect(failureDialog()!.querySelector('.settings-failure-detail')!.textContent).toBe(
      "Some files in your notes folder couldn't be deleted.",
    );
  });

  // 2.0.8 QA (ledger D7): a dev build refused a production install's folder
  // said only that the reset failed and settings "may not have been fully
  // removed", though the refusal removes nothing.
  it('says a refused reset removed nothing, and why', async () => {
    await failFullReset({
      onreset: vi.fn().mockRejectedValue({ kind: 'refused', reason: 'production install' }),
    });

    expect(failureDialog()!.querySelector('.modal-title')!.textContent).toBe(
      "Full reset didn't run. Nothing was removed.",
    );
    const details = [...failureDialog()!.querySelectorAll('.settings-failure-detail')].map(
      (paragraph) => paragraph.textContent,
    );
    expect(details).toEqual([
      'Your notes folder, or a folder around or inside it, may belong to another build of FUTO Notes: production and development builds keep their notes apart.',
    ]);
  });

  it('reloads instead of closing, whichever way the user leaves', async () => {
    const onclose = vi.fn();
    const onfailedresetdismiss = vi.fn();
    const close = await failFullReset({ onclose, onfailedresetdismiss });

    close.click();
    document.querySelector<HTMLButtonElement>('.settings-close')!.click();

    expect(onfailedresetdismiss).toHaveBeenCalledTimes(2);
    expect(onclose).not.toHaveBeenCalled();
  });

  it('reloads even while Settings could not otherwise close', async () => {
    onRecoveryKeyScreen = true;
    const onfailedresetdismiss = vi.fn();
    const close = await failFullReset({ onfailedresetdismiss });

    close.click();

    expect(onfailedresetdismiss).toHaveBeenCalledTimes(1);
  });

  // Settings' own controls stay in the page under the message, so its guards still hold.
  it('does not reload while a second reset started under its message runs', async () => {
    const onclose = vi.fn();
    const onfailedresetdismiss = vi.fn();
    await failFullReset({
      onclose,
      onfailedresetdismiss,
      onreset: vi
        .fn()
        .mockRejectedValueOnce(failure)
        .mockReturnValueOnce(new Promise<void>(() => {})),
    });

    document.querySelector<HTMLButtonElement>('.settings-btn-danger')!.click();
    await vi.waitFor(() => expect(failureDialog()).toBeUndefined());
    document.querySelector<HTMLElement>('.modal-backdrop')!.click();

    expect(onfailedresetdismiss).not.toHaveBeenCalled();
    expect(onclose).not.toHaveBeenCalled();
  });

  it('does not reload while a sync connection started under its message runs', async () => {
    const onfailedresetdismiss = vi.fn();
    await failFullReset({ onfailedresetdismiss });

    syncConnecting = true;
    document.querySelector<HTMLElement>('.modal-backdrop')!.click();

    expect(onfailedresetdismiss).not.toHaveBeenCalled();
  });
});
