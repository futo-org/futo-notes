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
    /** A recovery key issued and not yet confirmed saved. */
    unsavedKey: null as string | null,
    replacesOld: false,
    hasRecoveryKey: true,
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
  recoveryKeyToSave: vi.fn(),
  confirmRecoveryKeySaved: vi.fn(),
  newRecoveryKey: vi.fn(),
  unlockWithRecoveryKey: vi.fn(),
  awaitHostedSignIn: vi.fn(),
  hostedAccount: vi.fn(),
  hostedBillingStatus: vi.fn(),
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
const KEY = '40GJ-48S4-4MK2-EA19-58NJ-RB9E-5WR3-2CHK-6GTK-CDSR-74X3-PF1X-7RZG-A04G';
const NEW_KEY = '0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000-0000';

function currentStep(): SetupStepOutput {
  if (!engine.signedIn) return { kind: 'signIn' };
  if (engine.pendingDeletion) return { kind: 'pendingDeletion', purgeAt: '2026-12-17T00:00:00Z' };
  if (!engine.region) return { kind: 'chooseRegion' };
  if (!engine.hasVault && !engine.entitled) return { kind: 'subscribe' };
  if (!engine.hasVault) return { kind: 'createVault' };
  if (engine.unsavedKey) return { kind: 'saveRecoveryKey' };
  if (!engine.unlocked) return { kind: 'unlock', hasRecoveryKey: engine.hasRecoveryKey };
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
    engine.unsavedKey = KEY;
    engine.replacesOld = false;
  });
  hostedMocks.recoveryKeyToSave.mockImplementation(async () =>
    engine.unsavedKey ? { recoveryKey: engine.unsavedKey, replacesOld: engine.replacesOld } : null,
  );
  hostedMocks.confirmRecoveryKeySaved.mockImplementation(async () => {
    engine.calls.push('confirmRecoveryKeySaved');
    engine.unsavedKey = null;
  });
  hostedMocks.newRecoveryKey.mockImplementation(async () => {
    engine.calls.push('newRecoveryKey');
    engine.unsavedKey = NEW_KEY;
    engine.replacesOld = true;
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
    unsavedKey: null,
    replacesOld: false,
    hasRecoveryKey: true,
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

    const account = await withBrowser(hook, () => hook.testConnectHosted({ serverUrl: SERVER }));

    expect(engine.calls).toEqual([
      'chooseRegion:us-east',
      'createVault',
      'confirmRecoveryKeySaved',
    ]);
    expect(hook.getHostedProgress().opened).toEqual([`${SERVER}/checkout/c1`]);
    expect(hook.getHostedProgress().recoveryKey).toBe(KEY);
    expect(account.step).toBe('ready');
    expect(account.email).toBe('person@example.test');
    expect(account.region).toBe('us-east');
    expect(syncMocks.connectHostedE2ee).toHaveBeenCalledTimes(1);
    expect(syncMocks.requestSync).toHaveBeenCalledTimes(1);
  });

  it('stops on the save screen with the key read and unconfirmed; the next connect confirms it', async () => {
    Object.assign(engine, { region: true, entitled: true });
    const hook = await freshModule();

    const stopped = await hook.testConnectHosted({
      serverUrl: SERVER,
      stopAtStep: 'saveRecoveryKey',
    });
    expect(stopped.step).toBe('saveRecoveryKey');
    expect(hook.getHostedProgress().recoveryKey).toBe(KEY);
    expect(engine.calls).toEqual(['createVault']);
    expect(syncMocks.connectHostedE2ee).not.toHaveBeenCalled();

    const ready = await hook.testConnectHosted({ serverUrl: SERVER });
    expect(ready.step).toBe('ready');
    expect(hook.getHostedProgress().recoveryKey).toBe(KEY);
    expect(engine.calls).toEqual(['createVault', 'confirmRecoveryKeySaved']);
  });

  it('runs the vault-exists shape by recovery key, the default door, with no subscribe step', async () => {
    Object.assign(engine, { hasVault: true, region: true });
    const hook = await freshModule();

    const account = await withBrowser(hook, () =>
      hook.testConnectHosted({ serverUrl: SERVER, recoveryKey: KEY }),
    );

    expect(engine.calls).toEqual(['unlockWithRecoveryKey']);
    expect(hostedMocks.beginHostedCheckout).not.toHaveBeenCalled();
    expect(account.step).toBe('ready');
  });

  it('refuses the recovery-key door for a vault that has no recovery key', async () => {
    Object.assign(engine, { hasVault: true, region: true, hasRecoveryKey: false });
    const hook = await freshModule();

    await expect(hook.testConnectHosted({ serverUrl: SERVER, recoveryKey: KEY })).rejects.toThrow(
      /no recovery key; pair it instead/,
    );
    expect(engine.calls).toEqual([]);
  });

  it('a new recovery key is read from the save screen and confirmed', async () => {
    Object.assign(engine, { region: true, entitled: true, hasVault: true, unlocked: true });
    const hook = await freshModule();

    expect(await hook.testNewRecoveryKey()).toBe(NEW_KEY);
    expect(engine.calls).toEqual(['newRecoveryKey', 'confirmRecoveryKeySaved']);
    expect(engine.unsavedKey).toBeNull();
  });
});

describe('testHostedSync: sign-in, the account and the banner', () => {
  beforeEach(resetEngine);

  it('signs in through the browser it publishes the URL to, and waits on the listener', async () => {
    engine.signedIn = false;
    Object.assign(engine, { region: true, hasVault: true });
    const hook = await freshModule();

    await withBrowser(hook, () => hook.testConnectHosted({ serverUrl: SERVER, recoveryKey: KEY }));

    expect(engine.calls).toEqual(['beginSignIn', 'unlockWithRecoveryKey']);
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

  it('refuses to unlock a vault it was given no recovery key for', async () => {
    Object.assign(engine, { region: true, hasVault: true });
    const hook = await freshModule();

    await expect(hook.testConnectHosted({ serverUrl: SERVER })).rejects.toThrow(
      /needs recoveryKey/,
    );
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
