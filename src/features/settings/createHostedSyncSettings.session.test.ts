import { expect, it, vi } from 'vitest';

const step = vi.hoisted(() => ({ kind: 'ready' as 'ready' | 'signIn' }));
const sync = vi.hoisted(() => ({
  connect: vi.fn(async () => {}),
  request: vi.fn(async () => ({})),
}));

vi.mock('$lib/platform/tauri', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  hostedServerUrl: async () => 'http://127.0.0.1:3925',
  probeSignInFlow: async () => ({ kind: 'hosted' }),
  minVaultPasswordLength: async () => 12,
  resumeHostedSignIn: async () => false,
  hostedCurrentStep: async () => ({ kind: step.kind }),
  hostedAccount: async () => ({ email: 'a@example.test', region: 'eu-central' }),
  hostedBillingStatus: async () => null,
  hostedSessions: async () => [],
  hostedHoldsVault: async () => true,
}));
vi.mock('$features/sync/syncServiceE2ee', () => ({
  connectHostedE2ee: sync.connect,
  forgetHostedE2ee: vi.fn(async () => {}),
}));
vi.mock('$features/sync/autoSync', () => ({ requestSync: sync.request }));

import { createHostedSyncSettings } from './createHostedSyncSettings.svelte';

// Signed out from another device (revoked, or the account deleted there), the
// Sync screen reads `signIn`. Signing in again as the same account has to hand
// sync the new session: before, the section still believed it had started
// syncing, so the account card came back with no cycle behind it.
it('signing in again after being signed out elsewhere starts syncing again', async () => {
  const hosted = createHostedSyncSettings();
  await hosted.load();
  expect(hosted.screen).toBe('account');
  expect(sync.connect).toHaveBeenCalledTimes(1);

  step.kind = 'signIn';
  await hosted.load();
  expect(hosted.screen).toBe('signIn');

  step.kind = 'ready';
  await hosted.load();
  expect(hosted.screen).toBe('account');
  expect(sync.connect).toHaveBeenCalledTimes(2);
  expect(sync.request).toHaveBeenCalledTimes(2);
});
