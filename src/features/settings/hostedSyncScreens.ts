/**
 * The hosted sync section's screens and the surface it renders from: what
 * `createHostedSyncSettings` implements and `HostedSyncSettingsSection.svelte`
 * takes as its prop.
 */

import type {
  AccountOutput,
  BillingStatusOutput,
  RegionOutput,
  SetupStepOutput,
} from '$lib/platform/tauri';
import type { HostedBanner } from '$features/sync/hostedBanner';

/** What the sync section says when the server refused a write.
    The rule itself lives in `hostedBanner.ts`, shared with the test hook. */
export type { HostedBanner };

/**
 * Which hosted screen to render.
 *
 * Seven of these are Rust's `SetupStep` verbatim (`account` is `ready`).
 * `recoveryKey` is not a step and deliberately has no Rust variant: it exists
 * only for as long as this object holds the string `createVault` — or, from
 * the account card, `newRecoveryKey` — handed back, and Rust keeps no copy to
 * hand over twice (ADR 0014, decision 5). `changeVaultPassword` is the
 * account card's other detour and is likewise not a step: the wizard is
 * finished and Rust answers `ready` throughout. `loading` and `unavailable`
 * are this shell's own — the moment before Rust has answered, and a server
 * that does not offer hosted sync at all.
 */
export type HostedScreen =
  | 'loading'
  | 'unavailable'
  | 'signIn'
  | 'chooseRegion'
  | 'subscribe'
  | 'createVault'
  | 'recoveryKey'
  | 'unlock'
  | 'account'
  | 'pendingDeletion'
  | 'changeVaultPassword';

/** The three doors on the unlock screen. */
export type UnlockDoor = 'vaultPassword' | 'scan' | 'recoveryKey';

/**
 * What the scan door is doing. Desktop only ever **shows** a code; the phone
 * does the scanning (ADR 0014, decision 6).
 *
 * `expired` is the one that needs reading carefully. The relay carries no
 * "declined" signal — a person who says no on their phone sends nothing at all
 * — so a decline and a walk-away reach this screen identically, as the code's
 * five minutes running out. `refused` is narrower and rarer: the relay would
 * not serve the pairing (already answered, or not this account's).
 */
export type PairingState = 'idle' | 'waiting' | 'received' | 'expired' | 'refused';

/**
 * What a browser window is currently open for: a first sign-in, the sign-in
 * that confirms an account deletion, or a checkout.
 */
export type HostedWait = 'signIn' | 'reauthenticate' | 'checkout' | null;

/** Rust's step, rendered. One entry per variant, so a new step cannot be
    silently swallowed by a fallback branch. */
export const SCREEN_FOR_STEP: Record<SetupStepOutput['kind'], HostedScreen> = {
  signIn: 'signIn',
  pendingDeletion: 'pendingDeletion',
  chooseRegion: 'chooseRegion',
  subscribe: 'subscribe',
  createVault: 'createVault',
  unlock: 'unlock',
  ready: 'account',
};

/**
 * Everything the hosted sync section renders from, and everything it can do.
 *
 * Declared as an interface rather than left implicit so the section's prop is
 * structural: a test drives every screen and every banner by handing it a
 * plain object, with no Tauri and no state machine behind it.
 */
export interface HostedSyncSettings {
  readonly screen: HostedScreen;
  readonly busy: boolean;
  readonly waiting: HostedWait;
  readonly error: string;
  readonly serverUrl: string;
  readonly email: string;
  readonly billing: BillingStatusOutput | null;
  /** The account card's reading of `GET /api/account`: region and usage. */
  readonly account: AccountOutput | null;
  /** The regions to choose from, on the region screen. */
  readonly regions: RegionOutput[];
  /** RFC 3339: when a pending deletion purges the account. */
  readonly purgeAt: string | null;
  /** On the sign-in screen: this device still holds part of a hosted vault
      (a revoked one keeps its key), so "Forget this vault" is offered. */
  readonly holdsVault: boolean;
  readonly banner: HostedBanner;
  /** Non-null only while the save-it-now screen is up. */
  readonly recoveryKey: string | null;
  /** True when the key on that screen replaced one a person already had. */
  readonly recoveryKeyReplaced: boolean;
  readonly minVaultPasswordLength: number;
  recoveryKeySaved: boolean;
  unlockDoor: UnlockDoor;
  selfHostedOpen: boolean;
  /** What the scan door is doing right now. */
  readonly pairing: PairingState;
  /** The string to draw as a QR code, straight from Rust. Non-null only
      while a live code is on screen. */
  readonly pairingPayload: string | null;
  /** RFC 3339, the relay's own deadline — what the countdown counts to. */
  readonly pairingExpiresAt: string | null;

  load(): Promise<void>;
  signIn(): Promise<void>;
  /** Debug builds: signs in as the hosted test stack's user `sub` with no
      browser — finishing the sign-in waiting now, or beginning one first. */
  debugSignIn(sub: string, email?: string): Promise<void>;
  cancelWaiting(): Promise<void>;
  chooseRegion(regionId: string): Promise<void>;
  subscribe(): Promise<void>;
  createVault(vaultPassword: string): Promise<void>;
  copyRecoveryKey(): Promise<void>;
  /** `path` stands in for the save dialog (the agent's `SaveRecoveryKey`). */
  saveRecoveryKeyToFile(path?: string): Promise<void>;
  continueAfterRecoveryKey(): Promise<void>;
  unlockWithPassword(vaultPassword: string): Promise<void>;
  unlockWithRecoveryKey(typed: string): Promise<void>;
  showPairingCode(): Promise<void>;
  cancelPairing(): Promise<void>;
  manageSubscription(): Promise<void>;
  /** Opens the FUTO account's own management page in the browser. */
  manageFutoAccount(): Promise<void>;
  beginChangeVaultPassword(): void;
  changeVaultPassword(newPassword: string): Promise<void>;
  newRecoveryKey(): Promise<void>;
  backToAccount(): Promise<void>;
  /** Asks first; signs in again when the server wants a recent sign-in. */
  deleteAccount(): Promise<void>;
  restoreAccount(): Promise<void>;
  /** Removes a row of Devices & access (asked there). This device's own row signs this device
      out. Rejects with the reason. */
  revokeSession(sessionId: string): Promise<void>;
  /** A pairing call found the hosted session refused: read the step again (it lands on sign-in). */
  sessionRefused(): Promise<void>;
  /** Asks first; then signs the browser out of the FUTO account too. */
  signOut(): Promise<void>;
  /** Asks first. Forgets this vault's key, account and tokens; notes stay. */
  forgetVault(): Promise<void>;
}
