// @vitest-environment jsdom
//
// The hosted sync section's puppet verbs, driven by a stand-in state machine.
//
// The wizard itself is owned by Rust's hosted_scenarios and Kotlin's
// HostedSetupModelTest; what is tested here is the agent's side of each screen:
// which verbs a step offers, and that each calls what its button calls.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

import HostedSyncSettingsSection from './HostedSyncSettingsSection.svelte';
import type { HostedSyncSettings } from './hostedSyncScreens';
import type { SyncSettings } from './createSyncSettings.svelte';
import type { AccountOutput, BillingStatusOutput } from '$features/sync/syncContract.generated';
import { registeredVerbs } from '$app/puppet/puppetRegistry';

function billing(overrides: Partial<BillingStatusOutput> = {}): BillingStatusOutput {
  return {
    entitled: true,
    status: 'active',
    source: 'web',
    productId: 'notes-monthly',
    expiresAt: null,
    graceUntil: null,
    willRenew: true,
    rails: { web: true, appStore: false, play: false },
    webCheckout: true,
    portal: 'linkOut',
    ...overrides,
  };
}

const ACCOUNT: AccountOutput = {
  userId: 'u1',
  sub: 'user_2abc',
  email: 'person@example.test',
  name: 'Test Person',
  region: { id: 'us-east', name: 'US East', description: 'Virginia', endpoint: 'https://s' },
  deletion: null,
  usage: { collections: 1, blobs: 3, storedBytes: 4096 },
};

function hostedStub(overrides: Partial<HostedSyncSettings> = {}): HostedSyncSettings {
  return {
    screen: 'signIn',
    busy: false,
    waiting: null,
    error: '',
    serverUrl: 'https://notes.futo.cloud',
    email: 'person@example.test',
    billing: null,
    account: null,
    regions: [],
    purgeAt: null,
    holdsVault: false,
    banner: 'none',
    recoveryKey: null,
    recoveryKeyReplaced: false,
    recoveryKeySaved: false,
    hasRecoveryKey: true,
    unlockDoor: 'scan',
    selfHostedOpen: false,
    pairing: 'idle',
    pairingPayload: null,
    pairingExpiresAt: null,
    load: vi.fn(async () => {}),
    signIn: vi.fn(async () => {}),
    debugSignIn: vi.fn(async () => {}),
    cancelWaiting: vi.fn(async () => {}),
    chooseRegion: vi.fn(async () => {}),
    subscribe: vi.fn(async () => {}),
    createVault: vi.fn(async () => {}),
    copyRecoveryKey: vi.fn(async () => {}),
    saveRecoveryKeyToFile: vi.fn(async () => {}),
    continueAfterRecoveryKey: vi.fn(async () => {}),
    unlockWithRecoveryKey: vi.fn(async () => {}),
    showPairingCode: vi.fn(async () => {}),
    cancelPairing: vi.fn(async () => {}),
    manageSubscription: vi.fn(async () => {}),
    manageFutoAccount: vi.fn(async () => {}),
    newRecoveryKey: vi.fn(async () => {}),
    deleteAccount: vi.fn(async () => {}),
    restoreAccount: vi.fn(async () => {}),
    revokeSession: vi.fn(async () => {}),
    sessionRefused: vi.fn(async () => {}),
    signOut: vi.fn(async () => {}),
    forgetVault: vi.fn(async () => {}),
    ...overrides,
  };
}

/** Today's self-hosted settings; only ever read through the disclosure. */
function syncStub(): SyncSettings {
  return {
    url: '',
    password: '',
    busy: false,
    status: '',
    lastSyncedAt: null,
    connected: false,
    passwordSaved: false,
    connecting: false,
    connectPhase: '',
    connectError: '',
    connect: vi.fn(async () => {}),
    cancelConnect: vi.fn(),
    resetConnection: vi.fn(async () => {}),
    forgetPassword: vi.fn(async () => {}),
    handleUrlClick: vi.fn(),
    syncNow: vi.fn(async () => {}),
  } as unknown as SyncSettings;
}

let target: HTMLDivElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement('div');
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

function render(overrides: Partial<HostedSyncSettings> = {}): HostedSyncSettings {
  const hosted = hostedStub(overrides);
  app = mount(HostedSyncSettingsSection, {
    target,
    props: {
      hosted,
      sync: syncStub(),
      backgroundError: false,
      backgroundErrorMessage: '',
      reconnecting: false,
    },
  });
  return hosted;
}

const offered = (): string[] => (flushSync(), registeredVerbs().map((verb) => verb.name));
const run = (name: string, args: Record<string, unknown> = {}) =>
  registeredVerbs()
    .find((verb) => verb.name === name)!
    .run(args);

describe("the agent's verbs: each step's controls, while that step is up", () => {
  it('sign-in: Log in with FUTO, the test sign-in and Use my own server, and nothing from later steps', async () => {
    const hosted = render({ screen: 'signIn' });
    expect(offered()).toEqual(['StartSignIn', 'DebugSignIn', 'ToggleOwnServer']);
    await run('StartSignIn');
    expect(hosted.signIn).toHaveBeenCalled();
    await run('DebugSignIn', { sub: 'puppet-1' });
    expect(hosted.debugSignIn).toHaveBeenCalledWith('puppet-1', undefined);
  });

  it('sign-in on a device that still holds a vault: Forget this vault is offered too', async () => {
    const hosted = render({ screen: 'signIn', holdsVault: true });
    expect(offered()).toEqual(['StartSignIn', 'ForgetVault', 'DebugSignIn', 'ToggleOwnServer']);
    expect(target.textContent).toContain('Forget this vault');
    await run('ForgetVault');
    expect(hosted.forgetVault).toHaveBeenCalled();
  });

  it('while the browser is open: the test sign-in stands in for it, and Cancel leaves', async () => {
    const hosted = render({ screen: 'signIn', busy: true, waiting: 'signIn' });
    expect(offered()).toEqual(expect.arrayContaining(['DebugSignIn', 'CancelWaitingForBrowser']));
    await run('DebugSignIn', { sub: 'puppet-1' });
    expect(hosted.debugSignIn).toHaveBeenCalledWith('puppet-1', undefined);
    await run('CancelWaitingForBrowser');
    expect(hosted.cancelWaiting).toHaveBeenCalled();
  });

  it('the region: one of the offered ids, never anything else', async () => {
    const hosted = render({
      screen: 'chooseRegion',
      regions: [ACCOUNT.region!, { ...ACCOUNT.region!, id: 'eu-central', name: 'EU Central' }],
    });
    offered();
    expect((await run('ChooseRegion', { regionId: 'mars' })).status).toBe(404);
    await run('ChooseRegion', { regionId: 'eu-central' });
    expect(hosted.chooseRegion).toHaveBeenCalledWith('eu-central');
  });

  it('subscribe: offered only where this build may sell on the web', () => {
    render({ screen: 'subscribe', billing: billing({ entitled: false, webCheckout: false }) });
    expect(offered()).not.toContain('Subscribe');
  });

  it('a disabled button refuses rather than doing nothing', async () => {
    const hosted = render({
      screen: 'subscribe',
      busy: true,
      billing: billing({ entitled: false, status: null, source: null }),
    });
    offered();
    expect((await run('Subscribe')).status).toBe(409);
    expect(hosted.subscribe).not.toHaveBeenCalled();
  });
});

describe("the agent's verbs: the vault's steps and the account card", () => {
  it('CreateVault: one button, no field, and it takes no argument', async () => {
    const hosted = render({ screen: 'createVault' });
    expect(offered()).toEqual(['CreateVault', 'ToggleOwnServer']);
    expect(target.querySelector('input')).toBeNull();
    expect(target.textContent).toContain('Create your vault');
    expect((await run('CreateVault')).status).toBe(200);
    expect(hosted.createVault).toHaveBeenCalledWith();
  });

  it('the recovery key: Continue waits for the checkbox, and Save takes a path', async () => {
    const hosted = render({ screen: 'recoveryKey', recoveryKey: 'ABCD-EFGH' });
    expect(offered()).toEqual(
      expect.arrayContaining(['CopyRecoveryKey', 'SaveRecoveryKey', 'SetRecoveryKeySaved']),
    );
    expect((await run('ContinueRecoveryKey')).status).toBe(409);
    expect(hosted.continueAfterRecoveryKey).not.toHaveBeenCalled();
    await run('SaveRecoveryKey', { path: '/tmp/key.txt' });
    expect(hosted.saveRecoveryKeyToFile).toHaveBeenCalledWith('/tmp/key.txt');
    await run('SetRecoveryKeySaved', { saved: true });
    expect(hosted.recoveryKeySaved).toBe(true);
  });

  it('the recovery key: a ticked box lets Continue confirm the save', async () => {
    const hosted = render({
      screen: 'recoveryKey',
      recoveryKey: 'ABCD-EFGH',
      recoveryKeySaved: true,
    });
    offered();
    await run('ContinueRecoveryKey');
    expect(hosted.continueAfterRecoveryKey).toHaveBeenCalled();
  });

  it('the recovery key screen has no way out: no own-server choice, first key or replacement', () => {
    render({ screen: 'recoveryKey', recoveryKey: 'ABCD-EFGH' });
    expect(offered()).not.toContain('ToggleOwnServer');
    expect(target.textContent).not.toContain('stopped working');
    unmount(app!);
    app = null;
    render({ screen: 'recoveryKey', recoveryKey: 'ABCD-EFGH', recoveryKeyReplaced: true });
    expect(offered()).not.toContain('ToggleOwnServer');
    expect(target.textContent).toContain('stopped working');
  });

  it('unlock: two doors, scan first; Unlock takes the typed recovery key', async () => {
    const hosted = render({ screen: 'unlock', unlockDoor: 'recoveryKey' });
    offered();
    expect(target.querySelectorAll('[role="radio"]')).toHaveLength(2);
    expect(target.textContent).not.toContain('password');
    expect(await run('UnlockVault', { recoveryKey: '' })).toMatchObject({ status: 409 });
    expect(hosted.unlockWithRecoveryKey).not.toHaveBeenCalled();
    await run('UnlockVault', { recoveryKey: 'ABCD-EFGH' });
    expect(hosted.unlockWithRecoveryKey).toHaveBeenCalledWith('ABCD-EFGH');
    await run('SelectUnlockMethod', { method: 'anotherDevice' });
    expect(hosted.unlockDoor).toBe('scan');
  });

  it('unlock a vault with no recovery key: only the scan door, and the line that says why', async () => {
    const hosted = render({ screen: 'unlock', unlockDoor: 'scan', hasRecoveryKey: false });
    expect(offered()).not.toContain('UnlockVault');
    expect(target.querySelectorAll('[role="radio"]')).toHaveLength(1);
    expect(target.textContent).toContain('has no recovery key');
    expect((await run('SelectUnlockMethod', { method: 'recoveryKey' }))?.status).toBe(409);
    expect(hosted.unlockDoor).toBe('scan');
  });

  it('the account card: Sign out goes through its confirmation', async () => {
    const hosted = render({
      screen: 'account',
      billing: billing(),
      account: ACCOUNT,
    });
    expect(offered()).toEqual(
      expect.arrayContaining([
        'ManageSubscription',
        'ManageFutoAccount',
        'ReplaceRecoveryKey',
        'DeleteAccount',
        'SignOutOfFuto',
      ]),
    );
    expect(offered()).not.toContain('OpenVaultPasswordChange');
    expect(target.textContent).not.toContain('password');
    await run('SignOutOfFuto', {});
    expect(hosted.signOut).toHaveBeenCalled();
    await run('ReplaceRecoveryKey', {});
    expect(hosted.newRecoveryKey).toHaveBeenCalled();
    await run('ManageFutoAccount', {});
    expect(hosted.manageFutoAccount).toHaveBeenCalled();
  });

  it('the account card: the account is deleted by asking', async () => {
    const hosted = render({ screen: 'account', billing: billing(), account: ACCOUNT });
    offered();
    await run('DeleteAccount', {});
    expect(hosted.deleteAccount).toHaveBeenCalled();
  });

  it('a store subscription is managed in its store, so there is no Manage button', () => {
    render({ screen: 'account', billing: billing({ source: 'appStore' }), account: ACCOUNT });
    expect(offered()).not.toContain('ManageSubscription');
    expect(target.textContent).toContain('App Store');
  });

  it('pending deletion: Restore, and no wizard or own-server choice', async () => {
    const hosted = render({
      screen: 'pendingDeletion',
      purgeAt: '2026-12-17T00:00:00Z',
      account: ACCOUNT,
    });
    expect(offered()).toEqual(['RestoreAccount']);
    await run('RestoreAccount');
    expect(hosted.restoreAccount).toHaveBeenCalled();
  });

  it('the paused-sync banner offers Subscribe on the account card', () => {
    render({ screen: 'account', banner: 'syncPaused', billing: billing(), account: ACCOUNT });
    expect(offered()).toContain('Subscribe');
    expect(target.textContent).not.toContain('Vault is full');
  });
});
