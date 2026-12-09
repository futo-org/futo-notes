import { afterEach, expect, it, vi } from 'vitest';

const writeClipboardText = vi.hoisted(() => vi.fn(async () => {}));
const signIn = vi.hoisted(() => {
  let finish = (): void => {};
  const finished = new Promise<void>((resolve) => (finish = resolve));
  return {
    begin: vi.fn(async () => 'http://127.0.0.1:3219/api/auth/oidc/start?state=s'),
    finish: vi.fn(async () => finish()),
    awaited: vi.fn(async () => (await finished, { kind: 'cancelled' as const })),
  };
});
const openExternalUrl = vi.hoisted(() => vi.fn());
const vault = vi.hoisted(() => ({
  step: { kind: 'signIn' } as { kind: string; hasRecoveryKey?: boolean },
  toSave: null as { recoveryKey: string; replacesOld: boolean } | null,
  create: vi.fn(async () => {}),
  confirm: vi.fn(async () => {}),
  replace: vi.fn(async () => {}),
}));
const account = vi.hoisted(() => ({
  signOut: vi.fn(async () => 'https://notes.example/account/sign-out'),
  page: vi.fn(async (sub: string) => `https://notes.example/account?sub=${sub}`),
  forget: vi.fn(async () => {}),
}));

vi.mock('$lib/platform/tauri', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  createHostedVault: vault.create,
  recoveryKeyToSave: async () => vault.toSave,
  confirmRecoveryKeySaved: vault.confirm,
  newRecoveryKey: vault.replace,
  hostedAccount: async () => ({ email: 'person@futo.org', region: null }),
  hostedBillingStatus: async () => null,
  beginHostedSignIn: signIn.begin,
  awaitHostedSignIn: signIn.awaited,
  debugFinishHostedSignIn: signIn.finish,
  hostedSignOut: account.signOut,
  hostedAccountPage: account.page,
  hostedCurrentStep: async () => vault.step,
  hostedHoldsVault: async () => false,
}));
vi.mock('$shared/dialogs/confirmDialog', () => ({ confirmDialog: async () => true }));
vi.mock('$features/sync/syncServiceE2ee', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  forgetHostedE2ee: account.forget,
  connectHostedE2ee: async () => {},
}));
vi.mock('$features/sync/autoSync', () => ({ requestSync: async () => ({}) }));
vi.mock('$lib/platform/openExternalUrl', () => ({ openExternalUrl }));
vi.mock('$lib/platform', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getPlatformFS: async () => ({ writeClipboardText }),
}));

import { puppetCopied } from '$app/puppet/puppetRegistry';
import type { AccountOutput } from '$features/sync/syncContract.generated';

import { createHostedSyncSettings } from './createHostedSyncSettings.svelte';

const KEY = 'ABCD-EFGH-JKMN-PQRS';

/** Creating the vault, with Rust then answering the save screen. */
async function createdVault() {
  vault.step = { kind: 'createVault' };
  vault.toSave = null;
  vault.create.mockImplementationOnce(async () => {
    vault.step = { kind: 'saveRecoveryKey' };
    vault.toSave = { recoveryKey: KEY, replacesOld: false };
  });
  const hosted = createHostedSyncSettings();
  await hosted.createVault();
  return hosted;
}

afterEach(() => {
  vault.step = { kind: 'signIn' };
  vault.toSave = null;
});

it('Creating a vault asks for nothing and lands on the save screen with the key Rust holds', async () => {
  const hosted = await createdVault();
  expect(vault.create).toHaveBeenCalledWith();
  expect(hosted.screen).toBe('recoveryKey');
  expect(hosted.recoveryKey).toBe(KEY);
  expect(hosted.recoveryKeyReplaced).toBe(false);
  expect(hosted.recoveryKeySaved).toBe(false);
});

it('Copy records the recovery key it put on the clipboard', async () => {
  const hosted = await createdVault();
  await hosted.copyRecoveryKey();
  expect(writeClipboardText).toHaveBeenCalledWith(KEY);
  expect(puppetCopied()?.text).toBe(KEY);
});

it('Continue confirms the save only once the box is ticked, then reads the step', async () => {
  const hosted = await createdVault();
  vault.confirm.mockClear();
  await hosted.continueAfterRecoveryKey();
  expect(vault.confirm).not.toHaveBeenCalled();
  expect(hosted.screen).toBe('recoveryKey');

  hosted.recoveryKeySaved = true;
  vault.confirm.mockImplementationOnce(async () => {
    vault.step = { kind: 'ready' };
    vault.toSave = null;
  });
  await hosted.continueAfterRecoveryKey();
  expect(vault.confirm).toHaveBeenCalledTimes(1);
  expect(hosted.screen).toBe('account');
  expect(hosted.recoveryKey).toBeNull();
});

it('A save screen found at a step read, as after a restart, shows the same key', async () => {
  vault.step = { kind: 'saveRecoveryKey' };
  vault.toSave = { recoveryKey: KEY, replacesOld: false };
  const hosted = createHostedSyncSettings();
  await hosted.sessionRefused();
  expect(hosted.screen).toBe('recoveryKey');
  expect(hosted.recoveryKey).toBe(KEY);
});

it('New recovery key asks first, then shows the replacement on the save screen', async () => {
  vault.step = { kind: 'ready' };
  vault.replace.mockImplementationOnce(async () => {
    vault.step = { kind: 'saveRecoveryKey' };
    vault.toSave = { recoveryKey: 'WXYZ-0123', replacesOld: true };
  });
  const hosted = createHostedSyncSettings();
  await hosted.newRecoveryKey();
  expect(vault.replace).toHaveBeenCalledTimes(1);
  expect(hosted.screen).toBe('recoveryKey');
  expect(hosted.recoveryKey).toBe('WXYZ-0123');
  expect(hosted.recoveryKeyReplaced).toBe(true);
});

it('A vault with no recovery key offers only the scan door', async () => {
  vault.step = { kind: 'unlock', hasRecoveryKey: false };
  const hosted = createHostedSyncSettings();
  hosted.unlockDoor = 'recoveryKey';
  await hosted.sessionRefused();
  expect(hosted.screen).toBe('unlock');
  expect(hosted.hasRecoveryKey).toBe(false);
  expect(hosted.unlockDoor).toBe('scan');
});

it('The unlock screen opens on the scan door', () => {
  expect(createHostedSyncSettings().unlockDoor).toBe('scan');
});

it('DebugSignIn with no sign-in waiting begins one without a browser, then finishes it', async () => {
  const hosted = createHostedSyncSettings();
  await hosted.debugSignIn('puppet-1');
  expect(signIn.begin).toHaveBeenCalledTimes(1);
  expect(openExternalUrl).not.toHaveBeenCalled();
  expect(signIn.finish).toHaveBeenCalledWith('puppet-1', undefined);
  expect(signIn.finish.mock.invocationCallOrder[0]).toBeGreaterThan(
    signIn.awaited.mock.invocationCallOrder[0],
  );
  expect(hosted.waiting).toBeNull();
});

it('Sign out then opens the page that signs the browser out of the FUTO account', async () => {
  openExternalUrl.mockClear();
  const hosted = createHostedSyncSettings();
  await hosted.signOut();
  expect(account.signOut).toHaveBeenCalledTimes(1);
  expect(openExternalUrl).toHaveBeenCalledWith('https://notes.example/account/sign-out');
  expect(account.forget).toHaveBeenCalled();
  expect(hosted.screen).toBe('signIn');
});

it('A sign-out that fails opens no page', async () => {
  openExternalUrl.mockClear();
  account.signOut.mockRejectedValueOnce(new Error('keyring refused'));
  const hosted = createHostedSyncSettings();
  await hosted.signOut();
  expect(openExternalUrl).not.toHaveBeenCalled();
  expect(hosted.error).not.toBe('');
});

it("Manage FUTO account opens the account page for this account's subject", async () => {
  openExternalUrl.mockClear();
  const hosted = createHostedSyncSettings();
  await hosted.manageFutoAccount();
  expect(account.page).not.toHaveBeenCalled();

  (hosted as unknown as { account: AccountOutput }).account = {
    userId: 'u1',
    sub: 'user_2abc',
    email: 'person@futo.org',
    name: 'Person',
    region: null,
    deletion: null,
    usage: { collections: 0, blobs: 0, storedBytes: 0 },
  };
  await hosted.manageFutoAccount();
  expect(account.page).toHaveBeenCalledWith('user_2abc');
  expect(openExternalUrl).toHaveBeenCalledWith('https://notes.example/account?sub=user_2abc');
});
