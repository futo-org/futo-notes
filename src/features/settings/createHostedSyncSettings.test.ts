import { expect, it, vi } from 'vitest';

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
const account = vi.hoisted(() => ({
  signOut: vi.fn(async () => 'https://notes.example/account/sign-out'),
  page: vi.fn(async (sub: string) => `https://notes.example/account?sub=${sub}`),
  forget: vi.fn(async () => {}),
}));

vi.mock('$lib/platform/tauri', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  createHostedVault: async () => 'ABCD-EFGH',
  beginHostedSignIn: signIn.begin,
  awaitHostedSignIn: signIn.awaited,
  debugFinishHostedSignIn: signIn.finish,
  hostedSignOut: account.signOut,
  hostedAccountPage: account.page,
  hostedCurrentStep: async () => ({ kind: 'signIn' }),
  hostedHoldsVault: async () => false,
}));
vi.mock('$shared/dialogs/confirmDialog', () => ({ confirmDialog: async () => true }));
vi.mock('$features/sync/syncServiceE2ee', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  forgetHostedE2ee: account.forget,
}));
vi.mock('$lib/platform/openExternalUrl', () => ({ openExternalUrl }));
vi.mock('$lib/platform', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getPlatformFS: async () => ({ writeClipboardText }),
}));

import { puppetCopied } from '$app/puppet/puppetRegistry';
import type { AccountOutput } from '$features/sync/syncContract.generated';

import { createHostedSyncSettings } from './createHostedSyncSettings.svelte';

it('Copy records the recovery key it put on the clipboard', async () => {
  const hosted = createHostedSyncSettings();
  await hosted.createVault('a vault password');
  await hosted.copyRecoveryKey();
  expect(writeClipboardText).toHaveBeenCalledWith('ABCD-EFGH');
  expect(puppetCopied()?.text).toBe('ABCD-EFGH');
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
