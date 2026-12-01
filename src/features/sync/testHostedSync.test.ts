import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { SetupStepOutput } from '$lib/platform/tauri/hostedSync';

/**
 * A stand-in for the hosted engine: the same facts Rust derives `current_step`
 * from, and the calls that change them. The tests below drive `connectHosted`
 * against it, so what they prove is that the hook follows whatever step it is
 * told — never that it replays a sequence of its own.
 */
const engine = vi.hoisted(() => {
  const state = {
    signedIn: false,
    region: false,
    entitled: false,
    hasVault: false,
    unlocked: false,
    calls: [] as string[],
    /** URLs handed out, so a test can prove the wait ended on the real poll. */
    checkoutVisited: false,
    signInVisited: false,
    /** When the last sign-in happened, as the server's ten-minute rule sees it. */
    recentSignIn: false,
    pendingDeletion: false,
  };
  return state;
});

const hostedMocks = vi.hoisted(() => ({
  hostedCurrentStep: vi.fn(),
  beginHostedSignIn: vi.fn(),
  hostedRegions: vi.fn(),
  chooseHostedRegion: vi.fn(),
  beginHostedCheckout: vi.fn(),
  awaitHostedEntitled: vi.fn(),
  createHostedVault: vi.fn(),
  unlockWithVaultPassword: vi.fn(),
  unlockWithRecoveryKey: vi.fn(),
  awaitHostedSignIn: vi.fn(),
  hostedAccount: vi.fn(),
  hostedBillingStatus: vi.fn(),
  hostedSessions: vi.fn(),
  deleteHostedAccount: vi.fn(),
  restoreHostedAccount: vi.fn(),
  revokeHostedSession: vi.fn(),
  beginPairing: vi.fn(),
  awaitPairing: vi.fn(),
  completePairing: vi.fn(),
  confirmPairing: vi.fn(),
  hostedSignOut: vi.fn(),
}));

const syncMocks = vi.hoisted(() => ({
  connectHostedE2ee: vi.fn(),
  forgetHostedE2ee: vi.fn(),
  requestSync: vi.fn(),
}));

vi.mock('$lib/platform/tauri/hostedSync', () => hostedMocks);
vi.mock('./syncServiceE2ee', () => ({
  connectHostedE2ee: syncMocks.connectHostedE2ee,
  forgetHostedE2ee: syncMocks.forgetHostedE2ee,
}));
vi.mock('./autoSync', () => ({ requestSync: syncMocks.requestSync }));

const SERVER = 'http://127.0.0.1:4242';

function currentStep(): SetupStepOutput {
  if (!engine.signedIn) return { kind: 'signIn' };
  if (engine.pendingDeletion) return { kind: 'pendingDeletion', purgeAt: '2026-12-17T00:00:00Z' };
  if (!engine.region) return { kind: 'chooseRegion' };
  if (!engine.hasVault && !engine.entitled) return { kind: 'subscribe' };
  if (!engine.hasVault) return { kind: 'createVault' };
  if (!engine.unlocked) return { kind: 'unlock' };
  return { kind: 'ready' };
}

function wireEngine() {
  hostedMocks.hostedCurrentStep.mockImplementation(async () => currentStep());

  hostedMocks.beginHostedSignIn.mockImplementation(
    async (_page: unknown, reauthenticate: boolean) => {
      engine.calls.push(reauthenticate ? 'beginSignIn:reauthenticate' : 'beginSignIn');
      engine.signInVisited = false;
      return `${SERVER}/api/auth/oidc/start?state=s`;
    },
  );
  hostedMocks.awaitHostedSignIn.mockImplementation(async () => {
    if (!(await pollUntil(() => engine.signInVisited))) return { kind: 'timedOut' as const };
    engine.signedIn = true;
    engine.recentSignIn = true;
    return { kind: 'signedIn' as const, session: session() };
  });
  hostedMocks.deleteHostedAccount.mockImplementation(async () => {
    if (!engine.recentSignIn) throw { kind: 'reauthenticationRequired' };
    engine.calls.push('deleteAccount');
    engine.pendingDeletion = true;
  });
  hostedMocks.restoreHostedAccount.mockImplementation(async () => {
    engine.calls.push('restoreAccount');
    engine.pendingDeletion = false;
  });

  hostedMocks.hostedRegions.mockImplementation(async () => [
    { id: 'us-east', name: 'US East', description: 'Virginia', endpoint: `${SERVER}:1` },
  ]);
  hostedMocks.chooseHostedRegion.mockImplementation(async (regionId: string) => {
    engine.calls.push(`chooseRegion:${regionId}`);
    engine.region = true;
  });

  hostedMocks.beginHostedCheckout.mockImplementation(async () => {
    if (engine.entitled) throw { kind: 'alreadySubscribed' };
    return `${SERVER}/checkout/c1`;
  });
  hostedMocks.awaitHostedEntitled.mockImplementation(async () => {
    if (!(await pollUntil(() => engine.checkoutVisited))) {
      return { kind: 'gaveUp' as const, status: status() };
    }
    engine.entitled = true;
    return { kind: 'entitled' as const, status: status() };
  });

  hostedMocks.createHostedVault.mockImplementation(async () => {
    engine.calls.push('createVault');
    engine.hasVault = true;
    engine.unlocked = true;
    return 'ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345';
  });
  hostedMocks.unlockWithVaultPassword.mockImplementation(async () => {
    engine.calls.push('unlockWithVaultPassword');
    engine.unlocked = true;
  });
  hostedMocks.unlockWithRecoveryKey.mockImplementation(async () => {
    engine.calls.push('unlockWithRecoveryKey');
    engine.unlocked = true;
  });

  hostedMocks.hostedAccount.mockImplementation(async () => ({
    userId: 'u1',
    email: 'person@example.test',
    name: 'Test Person',
    region: engine.region
      ? { id: 'us-east', name: 'US East', description: 'Virginia', endpoint: SERVER }
      : null,
    deletion: engine.pendingDeletion
      ? { requestedAt: '2026-11-17T00:00:00Z', purgeAt: '2026-12-17T00:00:00Z' }
      : null,
    usage: { collections: 1, blobs: 0, storedBytes: 0 },
  }));
  hostedMocks.hostedBillingStatus.mockImplementation(async () => status());

  hostedMocks.beginPairing.mockImplementation(async () => ({
    payload: '{"futo_notes_pairing":1,"id":"p1"}',
    expiresAt: '2026-09-16T00:05:00Z',
  }));
  hostedMocks.awaitPairing.mockImplementation(async () => {
    engine.unlocked = true;
    return { kind: 'paired' as const };
  });
  hostedMocks.completePairing.mockImplementation(async () => {
    engine.calls.push('completePairing');
    return { deviceName: 'Kitchen laptop', platform: 'desktop' };
  });
  hostedMocks.confirmPairing.mockImplementation(async () => {
    engine.calls.push('confirmPairing');
  });
  hostedMocks.hostedSignOut.mockImplementation(async (url?: string) => {
    engine.calls.push(`signOut:${url ?? 'compiled-in'}`);
    engine.signedIn = false;
    engine.unlocked = false;
  });
}

/** Waits for the driver's visit the way the engine waits for the server. */
async function pollUntil(done: () => boolean, attempts = 200): Promise<boolean> {
  for (let attempt = 0; attempt < attempts; attempt += 1) {
    if (done()) return true;
    await new Promise((resolve) => setTimeout(resolve, 1));
  }
  return false;
}

function session() {
  return { userId: 'u1', email: 'person@example.test', name: 'Test Person' };
}

function status() {
  return {
    entitled: engine.entitled,
    status: engine.entitled ? 'active' : 'expired',
    source: engine.entitled ? 'web' : null,
    productId: null,
    expiresAt: null,
    graceUntil: null,
    willRenew: engine.entitled,
    rails: { web: true, appStore: false, play: false },
    webCheckout: true,
    portal: 'linkOut',
  };
}

async function freshModule() {
  vi.resetModules();
  return import('./testHostedSync');
}

/** Runs a hosted call with a browser that visits whatever URL is published. */
async function withBrowser<T>(
  hook: typeof import('./testHostedSync'),
  work: () => Promise<T>,
): Promise<T> {
  const running = work();
  const visit = setInterval(() => {
    const url = hook.getHostedProgress().openUrl;
    if (url?.includes('/checkout/')) engine.checkoutVisited = true;
    if (url?.includes('/api/auth/oidc/start')) engine.signInVisited = true;
  }, 1);
  try {
    return await running;
  } finally {
    clearInterval(visit);
  }
}

function resetEngine(): void {
  Object.assign(engine, {
    signedIn: true,
    region: false,
    entitled: false,
    hasVault: false,
    unlocked: false,
    calls: [],
    checkoutVisited: false,
    signInVisited: false,
    recentSignIn: false,
    pendingDeletion: false,
  });
  for (const mock of Object.values(hostedMocks)) mock.mockReset();
  for (const mock of Object.values(syncMocks)) mock.mockReset();
  wireEngine();
}

describe('testHostedSync: the wizard', () => {
  beforeEach(resetEngine);

  it('runs the no-vault shape to a first sync, choosing a region and paying in a browser', async () => {
    const hook = await freshModule();

    const account = await withBrowser(hook, () =>
      hook.testConnectHosted({ serverUrl: SERVER, vaultPassword: 'a long enough password' }),
    );

    expect(engine.calls).toEqual(['chooseRegion:us-east', 'createVault']);
    expect(hook.getHostedProgress().opened).toEqual([`${SERVER}/checkout/c1`]);
    expect(hook.getHostedProgress().recoveryKey).toBe('ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345');
    expect(account.step).toBe('ready');
    expect(account.email).toBe('person@example.test');
    expect(account.region).toBe('us-east');
    expect(syncMocks.connectHostedE2ee).toHaveBeenCalledTimes(1);
    expect(syncMocks.requestSync).toHaveBeenCalledTimes(1);
  });

  it('runs the vault-exists shape by vault password, with no subscribe step', async () => {
    Object.assign(engine, { hasVault: true, region: true });
    const hook = await freshModule();

    const account = await withBrowser(hook, () =>
      hook.testConnectHosted({ serverUrl: SERVER, vaultPassword: 'a long enough password' }),
    );

    expect(engine.calls).toEqual(['unlockWithVaultPassword']);
    expect(hook.getHostedProgress().opened).toEqual([]);
    expect(hostedMocks.beginHostedCheckout).not.toHaveBeenCalled();
    expect(account.step).toBe('ready');
  });

  it('runs the vault-exists shape by recovery key', async () => {
    Object.assign(engine, { hasVault: true, region: true });
    const hook = await freshModule();

    await withBrowser(hook, () =>
      hook.testConnectHosted({
        serverUrl: SERVER,
        door: 'recoveryKey',
        recoveryKey: 'ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345',
      }),
    );

    expect(engine.calls).toEqual(['unlockWithRecoveryKey']);
  });
});

describe('testHostedSync: sign-in, the account and the banner', () => {
  beforeEach(resetEngine);

  it('signs in through the browser it publishes the URL to, and waits on the listener', async () => {
    engine.signedIn = false;
    Object.assign(engine, { region: true, hasVault: true });
    const hook = await freshModule();

    await withBrowser(hook, () =>
      hook.testConnectHosted({ serverUrl: SERVER, vaultPassword: 'a long enough password' }),
    );

    expect(engine.calls).toEqual(['beginSignIn', 'unlockWithVaultPassword']);
    expect(hook.getHostedProgress().opened).toEqual([`${SERVER}/api/auth/oidc/start?state=s`]);
    expect(hook.getHostedProgress().openUrl).toBeNull();
  });

  it('signs in again before a deletion the server wants a recent sign-in for', async () => {
    Object.assign(engine, { region: true, entitled: true, hasVault: true, unlocked: true });
    const hook = await freshModule();

    const account = await withBrowser(hook, () => hook.testDeleteHostedAccount());

    expect(engine.calls).toEqual(['beginSignIn:reauthenticate', 'deleteAccount']);
    // The new session replaced the old one, so sync is handed it at once.
    expect(syncMocks.connectHostedE2ee).toHaveBeenCalledTimes(1);
    expect(account.step).toBe('pendingDeletion');
    expect(account.purgeAt).toBe('2026-12-17T00:00:00Z');

    const restored = await hook.testRestoreHostedAccount();
    expect(restored.step).toBe('ready');
    expect(syncMocks.requestSync).toHaveBeenCalledTimes(1);
  });

  it('starts syncing without a sign-in when Rust already answers ready', async () => {
    Object.assign(engine, { region: true, entitled: true, hasVault: true, unlocked: true });
    const hook = await freshModule();

    const account = await hook.testConnectHosted({ serverUrl: SERVER });

    expect(hostedMocks.beginHostedSignIn).not.toHaveBeenCalled();
    expect(engine.calls).toEqual([]);
    expect(account.step).toBe('ready');
  });

  it('refuses to create a vault it was given no password for', async () => {
    const hook = await freshModule();

    await expect(
      withBrowser(hook, () => hook.testConnectHosted({ serverUrl: SERVER })),
    ).rejects.toThrow(/vaultPassword is required/);
  });

  it('publishes a pairing code as a string and syncs once the key arrives', async () => {
    Object.assign(engine, { signedIn: true, region: true, entitled: true, hasVault: true });
    const hook = await freshModule();

    const account = await hook.testShowPairingCode();

    expect(hook.getHostedProgress().pairingExpiresAt).toBe('2026-09-16T00:05:00Z');
    // Cleared once the wait ends — a spent code is not still on screen.
    expect(hook.getHostedProgress().pairingPayload).toBeNull();
    expect(hook.getHostedProgress().pairing).toBe('received');
    expect(account.step).toBe('ready');
    expect(syncMocks.requestSync).toHaveBeenCalledTimes(1);
  });

  it('reads a scanned code before sending anything', async () => {
    const hook = await freshModule();

    const shown = await hook.testAcceptPairing('{"futo_notes_pairing":1,"id":"p1"}');

    expect(shown.deviceName).toBe('Kitchen laptop');
    expect(engine.calls).toEqual(['completePairing', 'confirmPairing']);
  });

  it('signs out against the server it was pointed at, not the compiled-in one', async () => {
    Object.assign(engine, {
      signedIn: true,
      region: true,
      entitled: true,
      hasVault: true,
      unlocked: true,
    });
    const hook = await freshModule();

    await hook.testConnectHosted({ serverUrl: SERVER });
    await hook.testHostedSignOut();

    expect(engine.calls).toEqual([`signOut:${SERVER}`]);
    expect(syncMocks.forgetHostedE2ee).toHaveBeenCalled();
  });

  // Otherwise a reset on a build that never ran a hosted scenario would build
  // an attempt against notes.futo.cloud and put a request on the wire.
  it('forgets nothing when no hosted server was ever named', async () => {
    const hook = await freshModule();

    await hook.testForgetHosted();

    expect(hostedMocks.hostedSignOut).not.toHaveBeenCalled();
  });

  it('forgets the secrets against the named server once one is known', async () => {
    Object.assign(engine, {
      signedIn: true,
      region: true,
      entitled: true,
      hasVault: true,
      unlocked: true,
    });
    const hook = await freshModule();

    await hook.testConnectHosted({ serverUrl: SERVER });
    await hook.testForgetHosted();
    await hook.testForgetHosted();

    expect(engine.calls).toEqual([`signOut:${SERVER}`]);
  });

  // A lapsed account with a vault reads first; the banner waits for a write
  // the server actually refused (ADR 0014, decision 3).
  it('raises the banner on a refused write, not on the billing reading', async () => {
    Object.assign(engine, {
      signedIn: true,
      region: true,
      hasVault: true,
      unlocked: true,
      entitled: false,
    });
    const hook = await freshModule();
    const { recordWriteRefusal } = await import('./hostedWriteRefusal.svelte');

    recordWriteRefusal(null);
    const lapsed = await hook.getHostedAccount();
    expect(lapsed.billing?.entitled).toBe(false);
    expect(lapsed.banner).toBe('none');

    recordWriteRefusal('subscriptionRequired');
    expect((await hook.getHostedAccount()).banner).toBe('syncPaused');
    expect(hook.getHostedRefusalBanner().banner).toBe('syncPaused');
  });
});
