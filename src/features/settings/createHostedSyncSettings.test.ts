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

vi.mock('$lib/platform/tauri', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  createHostedVault: async () => 'ABCD-EFGH',
  beginHostedSignIn: signIn.begin,
  awaitHostedSignIn: signIn.awaited,
  debugFinishHostedSignIn: signIn.finish,
}));
vi.mock('$lib/platform/openExternalUrl', () => ({ openExternalUrl }));
vi.mock('$lib/platform', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getPlatformFS: async () => ({ writeClipboardText }),
}));

import { puppetCopied } from '$app/puppet/puppetRegistry';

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
