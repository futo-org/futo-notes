/**
 * The hosted half of `window.__testSync` — how the cross-platform suite drives
 * Log in with FUTO, the region, checkout, vault creation, the three unlock
 * doors, pairing, the account card, devices, deletion and sign out on the real
 * desktop app.
 *
 * Three things about the shape here are deliberate.
 *
 * **It obeys `current_step`; it does not know a sequence.** `connectHosted`
 * loops: ask Rust which screen we are on, do that one thing, ask again. That is
 * the same discipline the wizard itself is held to (ADR 0014 decision 3 — no
 * shell keeps a wizard position), and it is why this is not a second copy of
 * the flow that could drift from `createHostedSyncSettings.svelte.ts`. Neither
 * file contains the order; Rust does.
 *
 * **The harness is the browser.** Sign-in and checkout finish in a browser, and
 * a test process cannot have one pop open on somebody's desktop. So instead of
 * calling `openExternalUrl`, this publishes the URL on `hostedProgress()` and
 * waits exactly as the app does. The driver (`tests/lib/hosted-stack-browser.mjs`)
 * follows it with a cookie jar — through mock-oidc's `/test/authorize` for a
 * sign-in, ending at this app's own loopback listener — and the wait then
 * completes on its own, through the real listener and `complete_sign_in`.
 *
 * **No token crosses.** Like the screens, this sees who is signed in and never a
 * session or storage token (ADR 0014; plan M3). The suite reaches the account
 * controls a shell never has (lapsing a subscription) with a session of its own.
 *
 * Installed only when `TEST_HOOKS_ENABLED` is true, alongside the rest of
 * `__testSync`.
 */

import {
  awaitHostedEntitled,
  awaitHostedSignIn,
  awaitPairing,
  beginHostedCheckout,
  beginHostedSignIn,
  beginPairing,
  chooseHostedRegion,
  completePairing,
  confirmPairing,
  createHostedVault,
  deleteHostedAccount,
  hostedAccount,
  hostedBillingStatus,
  hostedCurrentStep,
  hostedRegions,
  hostedSignOut,
  restoreHostedAccount,
  revokeHostedSession,
  unlockWithRecoveryKey,
  unlockWithVaultPassword,
  type BillingStatusOutput,
  type ReturnPageInput,
  type RevokeOutcomeOutput,
  type SetupStepOutput,
} from '$lib/platform/tauri/hostedSync';
import { accessList, type AccessSessionOutput } from '$lib/platform/tauri/agentPairing';

import { requestSync } from './autoSync';
import { hostedBanner, type HostedBanner } from './hostedBanner';
import { hostedErrorVariant } from './hostedSyncErrors';
import { currentWriteRefusal } from './hostedWriteRefusal.svelte';
import type { WriteRefusalOutput } from './syncContract.generated';
import { connectHostedE2ee, forgetHostedE2ee } from './syncServiceE2ee';

/** Which door a `connectHosted` should take when the vault already exists. */
export type TestUnlockDoor = 'vaultPassword' | 'recoveryKey';

export interface HostedConnectOptions {
  /** The hosted test stack this run is against. Required: the compiled-in
      hosted address is the real service, and a test must never reach it. */
  serverUrl: string;
  /** The region to choose; the deployment's first when left out. */
  regionId?: string;
  /** Used to create the vault, and to unlock through the password door. */
  vaultPassword?: string;
  /** Used by the recovery-key door — the string `create` handed back. */
  recoveryKey?: string;
  /** Which door to take if the account already has a vault. */
  door?: TestUnlockDoor;
  /**
   * Stop when Rust answers this step, without acting on it.
   *
   * The pairing scenario needs a device that is signed in and still locked —
   * the state a person is in while they hold a QR code up to their phone — and
   * there is no other way to reach it, because every other path through
   * `unlock` unlocks.
   */
  stopAtStep?: SetupStepOutput['kind'];
}

/**
 * What the driver watches while a hosted call is in flight.
 *
 * `openUrl` is the whole point: it is non-null exactly while the flow is
 * waiting on something that finishes in a browser.
 */
export interface HostedProgress {
  /** Rust's answer to "which screen", or `null` before the first read. */
  step: SetupStepOutput['kind'] | null;
  /** A URL the driver must visit for the current wait to finish. */
  openUrl: string | null;
  /** Every URL this flow asked for, in order — sign-in, then checkout. */
  opened: string[];
  /** The recovery key, for the one call that produced it. Never re-fetched. */
  recoveryKey: string | null;
  /** A live pairing code, while one is on screen. */
  pairingPayload: string | null;
  /** RFC 3339: the relay's own deadline for that code. */
  pairingExpiresAt: string | null;
  /** Mirrors the shell's four pairing states. */
  pairing: 'idle' | 'waiting' | 'received' | 'expired' | 'refused';
}

/** The account card, as the suite reads it. */
export interface HostedAccount {
  step: SetupStepOutput['kind'];
  email: string;
  /** The region's id, once one is chosen. */
  region: string | null;
  /** RFC 3339, while a deletion is pending. */
  purgeAt: string | null;
  billing: BillingStatusOutput | null;
  banner: HostedBanner;
}

/** The banner a refused cycle earned on its own, with no billing call. */
export interface HostedRefusalBanner {
  banner: HostedBanner;
  writeRefusal: WriteRefusalOutput | null;
}

export interface TestHostedSyncApi {
  connectHosted(options: HostedConnectOptions): Promise<HostedAccount>;
  hostedProgress(): HostedProgress;
  hostedAccount(): Promise<HostedAccount>;
  hostedRefusalBanner(): HostedRefusalBanner;
  hostedSubscribe(): Promise<HostedAccount>;
  hostedDevices(): Promise<AccessSessionOutput[]>;
  revokeHostedDevice(sessionId: string): Promise<RevokeOutcomeOutput>;
  deleteHostedAccount(): Promise<HostedAccount>;
  restoreHostedAccount(): Promise<HostedAccount>;
  showPairingCode(): Promise<HostedAccount>;
  acceptPairing(scanned: string): Promise<{ deviceName: string; platform: string }>;
  hostedSignOut(): Promise<void>;
  forgetHosted(): Promise<void>;
}

/**
 * Where this device's hosted flow is pointed.
 *
 * Remembered so `forgetHosted()` can clear the secret store against the same
 * loopback address instead of the compiled-in production one — a reset between
 * scenarios must never put a request on the wire to the real service.
 */
let hostedServerUrl: string | null = null;

let progress: HostedProgress = freshProgress();

/** No person reads it, but the listener still serves one. */
const RETURN_PAGE: ReturnPageInput = { lang: 'en', title: 'FUTO Notes', body: 'Test sign-in.' };

function freshProgress(): HostedProgress {
  return {
    step: null,
    openUrl: null,
    opened: [],
    recoveryKey: null,
    pairingPayload: null,
    pairingExpiresAt: null,
    pairing: 'idle',
  };
}

/** Publishes a URL the driver has to visit, and records that it was asked for. */
function waitOnBrowser(url: string): void {
  progress = { ...progress, openUrl: url, opened: [...progress.opened, url] };
}

function browserDone(): void {
  progress = { ...progress, openUrl: null };
}

export function getHostedProgress(): HostedProgress {
  return progress;
}

export async function getHostedAccount(): Promise<HostedAccount> {
  const step = await hostedCurrentStep(hostedServerUrl ?? undefined);
  progress = { ...progress, step: step.kind };
  if (step.kind === 'signIn') {
    return {
      step: step.kind,
      email: '',
      region: null,
      purgeAt: null,
      billing: null,
      banner: 'none',
    };
  }
  const account = await hostedAccount();
  const billing = await hostedBillingStatus();
  return {
    step: step.kind,
    email: account.email,
    region: account.region?.id ?? null,
    purgeAt: account.deletion?.purgeAt ?? null,
    billing,
    banner: hostedBanner(step.kind === 'ready', currentWriteRefusal()),
  };
}

/**
 * The same rule, asked WITHOUT a billing reading — which is how the suite
 * proves the banner is there before anybody opens the account screen. Every
 * thing it answers came out of the last completed cycle.
 */
export function getHostedRefusalBanner(): HostedRefusalBanner {
  const writeRefusal = currentWriteRefusal();
  return { banner: hostedBanner(true, writeRefusal), writeRefusal };
}

/** A sign-in through the browser: publish the URL, wait for the listener. */
async function signInThroughBrowser(reauthenticate: boolean): Promise<void> {
  waitOnBrowser(await beginHostedSignIn(RETURN_PAGE, reauthenticate, hostedServerUrl ?? undefined));
  try {
    const outcome = await awaitHostedSignIn();
    if (outcome.kind !== 'signedIn') {
      throw new Error(`the sign-in ended as ${outcome.kind}`);
    }
  } finally {
    browserDone();
  }
}

/** A checkout through the browser: publish the URL, wait for entitlement. */
async function checkoutThroughBrowser(): Promise<void> {
  waitOnBrowser(await beginHostedCheckout());
  try {
    const outcome = await awaitHostedEntitled();
    if (outcome.kind !== 'entitled') throw new Error(`checkout ended as ${outcome.kind}`);
  } finally {
    browserDone();
  }
}

/**
 * Runs the hosted wizard to a first sync, whatever shape the account is in.
 *
 * Step-driven, with a bound on how many transitions it will make: each branch
 * moves the flow forward exactly once and then re-reads, so a step that cannot
 * advance fails with what it was stuck on rather than spinning.
 */
export async function testConnectHosted(options: HostedConnectOptions): Promise<HostedAccount> {
  hostedServerUrl = options.serverUrl;
  progress = freshProgress();

  // Two more than the longest real path (signIn → chooseRegion → subscribe →
  // createVault → ready).
  const MAX_TRANSITIONS = 8;
  for (let transition = 0; transition < MAX_TRANSITIONS; transition += 1) {
    const step = await hostedCurrentStep(options.serverUrl);
    progress = { ...progress, step: step.kind };
    if (step.kind === options.stopAtStep) return getHostedAccount();

    switch (step.kind) {
      case 'signIn':
        await signInThroughBrowser(false);
        break;
      case 'pendingDeletion':
        throw new Error('connectHosted: the account is pending deletion; restore it first');
      case 'chooseRegion': {
        const regions = await hostedRegions(options.serverUrl);
        const region = options.regionId ?? regions[0]?.id;
        if (!region) throw new Error('connectHosted: the server offers no region');
        await chooseHostedRegion(region);
        break;
      }
      case 'subscribe':
        await checkoutThroughBrowser();
        break;
      case 'createVault': {
        if (!options.vaultPassword) {
          throw new Error('connectHosted: this account has no vault, so vaultPassword is required');
        }
        // The only time the key exists. Nothing re-fetches it, here or in Rust.
        progress = { ...progress, recoveryKey: await createHostedVault(options.vaultPassword) };
        break;
      }
      case 'unlock': {
        const door = options.door ?? 'vaultPassword';
        if (door === 'recoveryKey') {
          if (!options.recoveryKey) {
            throw new Error('connectHosted: the recovery-key door needs recoveryKey');
          }
          await unlockWithRecoveryKey(options.recoveryKey);
        } else {
          if (!options.vaultPassword) {
            throw new Error('connectHosted: the vault-password door needs vaultPassword');
          }
          await unlockWithVaultPassword(options.vaultPassword);
        }
        break;
      }
      case 'ready': {
        await startSyncing();
        return getHostedAccount();
      }
    }
  }
  throw new Error(
    `connectHosted: still on "${progress.step}" after ${MAX_TRANSITIONS} transitions`,
  );
}

/** The paused-sync banner's Subscribe: checkout, then a cycle. */
export async function testHostedSubscribe(): Promise<HostedAccount> {
  await checkoutThroughBrowser();
  await requestSync();
  return getHostedAccount();
}

/** This account's signed-in devices: the device rows of Devices & access. */
export async function testHostedDevices(): Promise<AccessSessionOutput[]> {
  return (await accessList()).sessions.filter((session) => session.kind === 'device');
}

export async function testRevokeHostedDevice(sessionId: string): Promise<RevokeOutcomeOutput> {
  const outcome = await revokeHostedSession(sessionId);
  if (outcome.kind === 'signedOut') {
    await forgetHostedE2ee();
    progress = freshProgress();
  }
  return outcome;
}

/**
 * The account card's Delete, past the confirmation a person taps through:
 * signs in again in the browser when the server wants a recent sign-in, hands
 * sync the new session, and sends the deletion once more — as the screen does.
 */
export async function testDeleteHostedAccount(): Promise<HostedAccount> {
  try {
    await deleteHostedAccount();
  } catch (error) {
    if (hostedErrorVariant(error)?.kind !== 'reauthenticationRequired') throw error;
    await signInThroughBrowser(true);
    await connectHostedE2ee();
    await deleteHostedAccount();
  }
  return getHostedAccount();
}

export async function testRestoreHostedAccount(): Promise<HostedAccount> {
  await restoreHostedAccount();
  await startSyncing();
  return getHostedAccount();
}

/**
 * Shows a pairing code and waits for the other device, on the device being set
 * up. The payload appears on `hostedProgress()` as a plain string, which is
 * what the suite passes to the other instance in place of a camera.
 */
export async function testShowPairingCode(): Promise<HostedAccount> {
  const code = await beginPairing();
  progress = {
    ...progress,
    pairing: 'waiting',
    pairingPayload: code.payload,
    pairingExpiresAt: code.expiresAt,
  };
  try {
    const outcome = await awaitPairing();
    progress = { ...progress, pairingPayload: null };
    if (outcome.kind !== 'paired') {
      progress = { ...progress, pairing: 'idle' };
      throw new Error(`showPairingCode: the wait ended as ${outcome.kind}`);
    }
    progress = { ...progress, pairing: 'received' };
  } catch (cause) {
    progress = { ...progress, pairingPayload: null };
    throw cause;
  }
  await startSyncing();
  return getHostedAccount();
}

/**
 * The scanning half, on the already-unlocked device: read the code, then send.
 *
 * Both calls, because the confirmation sheet a person taps through has no
 * automated equivalent — what it gates is `confirmPairing`, and the name this
 * returns is what that sheet would have shown.
 */
export async function testAcceptPairing(
  scanned: string,
): Promise<{ deviceName: string; platform: string }> {
  const shown = await completePairing(scanned);
  await confirmPairing();
  return { deviceName: shown.deviceName, platform: shown.platform };
}

export async function testHostedSignOut(): Promise<void> {
  await hostedSignOut(hostedServerUrl ?? undefined);
  await forgetHostedE2ee();
  progress = freshProgress();
}

/**
 * Drops this device's hosted secrets between scenarios, so the next one starts
 * on a device that has never been set up.
 *
 * A no-op when nothing pointed this build at a hosted server: without a
 * remembered loopback address the sign-out would build an attempt against the
 * compiled-in production host, and a test run must not put a request on the
 * wire to the real service.
 */
export async function testForgetHosted(): Promise<void> {
  if (!hostedServerUrl) return;
  await hostedSignOut(hostedServerUrl);
  await forgetHostedE2ee();
  hostedServerUrl = null;
  progress = freshProgress();
}

/** The end of the wizard: hand Rust's secrets to the engine, run a cycle. */
async function startSyncing(): Promise<void> {
  await connectHostedE2ee();
  await requestSync();
}

export function hostedTestApi(): TestHostedSyncApi {
  return {
    connectHosted: testConnectHosted,
    hostedProgress: getHostedProgress,
    hostedAccount: getHostedAccount,
    hostedRefusalBanner: getHostedRefusalBanner,
    hostedSubscribe: testHostedSubscribe,
    hostedDevices: testHostedDevices,
    revokeHostedDevice: testRevokeHostedDevice,
    deleteHostedAccount: testDeleteHostedAccount,
    restoreHostedAccount: testRestoreHostedAccount,
    showPairingCode: testShowPairingCode,
    acceptPairing: testAcceptPairing,
    hostedSignOut: testHostedSignOut,
    forgetHosted: testForgetHosted,
  };
}
