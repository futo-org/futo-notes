/**
 * The desktop IPC surface for hosted sync setup.
 *
 * Every function here forwards one `e2ee_hosted_*` Tauri command and nothing
 * else. The sequence — which screen comes next, what a restart resumes to,
 * when a secret is kept — belongs to `futo_notes_sync::HostedSetup` and is
 * never reconstructed on this side (ADR 0014). In particular
 * `currentStep` is the only source of the wizard's position: no caller may
 * remember one.
 *
 * The types come from the generated Rust IPC contract, which is why this is a
 * type-only import of a file that happens to live under `features/sync`.
 */

import { invoke } from './invoke';

import type {
  AccountOutput,
  BillingStatusOutput,
  EntitlementOutcomeOutput,
  HostedSessionOutput,
  PairingCodeOutput,
  PairingOutcomeOutput,
  RecoveryKeyToSaveOutput,
  RegionOutput,
  ReturnPageInput,
  RevokeOutcomeOutput,
  ScannedPairingOutput,
  SetupStepOutput,
  SignInFlowOutput,
  SignInOutcomeOutput,
} from '$features/sync/syncContract.generated';

export type {
  AccountOutput,
  BillingStatusOutput,
  EntitlementOutcomeOutput,
  HostedSessionOutput,
  PairingCodeOutput,
  PairingOutcomeOutput,
  RecoveryKeyToSaveOutput,
  RegionOutput,
  ReturnPageInput,
  RevokeOutcomeOutput,
  ScannedPairingOutput,
  SetupStepOutput,
  SignInFlowOutput,
  SignInOutcomeOutput,
};

/** Where hosted sync lives. Compiled into Rust; a debug build may differ. */
export function hostedServerUrl(): Promise<string> {
  return invoke<string>('e2ee_hosted_server_url');
}

/** Which sign-in a server wants, read from its capability document. */
export function probeSignInFlow(serverUrl: string): Promise<SignInFlowOutput> {
  return invoke<SignInFlowOutput>('e2ee_hosted_probe', { serverUrl });
}

/**
 * Starts a sign-in and answers with the URL to open in the system browser.
 * Rust listens on a loopback port for the browser's return and completes the
 * sign-in itself; `awaitHostedSignIn` says how it ended. Nothing about the
 * return — its code, the session, a token — ever reaches this side.
 * `reauthenticate` makes the provider ask for credentials again, which
 * deleting the account needs. `returnPage` is what the browser shows when it
 * comes back.
 */
export function beginHostedSignIn(
  returnPage: ReturnPageInput,
  reauthenticate = false,
  serverUrl?: string,
): Promise<string> {
  return invoke<string>('e2ee_hosted_begin_sign_in', {
    serverUrl: serverUrl ?? null,
    reauthenticate,
    returnPage,
  });
}

/**
 * Listens again for a sign-in begun before the app last quit, while the
 * browser can still finish it. `false` when there is none to resume.
 */
export function resumeHostedSignIn(
  returnPage: ReturnPageInput,
  serverUrl?: string,
): Promise<boolean> {
  return invoke<boolean>('e2ee_hosted_resume_sign_in', {
    serverUrl: serverUrl ?? null,
    returnPage,
  });
}

/** Waits for the browser to come back; rejects with what the person can act on. */
export function awaitHostedSignIn(): Promise<SignInOutcomeOutput> {
  return invoke<SignInOutcomeOutput>('e2ee_hosted_await_sign_in');
}

/** Forgets the sign-in in progress and stops listening: the browser was abandoned. */
export function cancelHostedSignIn(serverUrl?: string): Promise<void> {
  return invoke<void>('e2ee_hosted_cancel_sign_in', { serverUrl: serverUrl ?? null });
}

/**
 * Debug builds only: finishes the sign-in waiting on the browser as the hosted
 * test stack's user `sub`, the way a browser would, so Puppet can sign in.
 * Rust refuses it in a release build and against anything but a local stack.
 */
export function debugFinishHostedSignIn(sub: string, email?: string): Promise<void> {
  return invoke<void>('e2ee_hosted_debug_finish_sign_in', { sub, email: email ?? null });
}

/** The regions this deployment offers. */
export function hostedRegions(serverUrl?: string): Promise<RegionOutput[]> {
  return invoke<RegionOutput[]>('e2ee_hosted_regions', { serverUrl: serverUrl ?? null });
}

export function hostedAccount(): Promise<AccountOutput> {
  return invoke<AccountOutput>('e2ee_hosted_account');
}

/** The FUTO account's management page for `sub`, to open in the browser. */
export function hostedAccountPage(sub: string): Promise<string> {
  return invoke<string>('e2ee_hosted_account_page', { sub });
}

/** Chooses the region, once; a region already chosen answers as it is. */
export function chooseHostedRegion(regionId: string): Promise<AccountOutput> {
  return invoke<AccountOutput>('e2ee_hosted_choose_region', { regionId });
}

/** Rejects with `reauthenticationRequired` when the sign-in is not recent. */
export function deleteHostedAccount(): Promise<AccountOutput> {
  return invoke<AccountOutput>('e2ee_hosted_delete_account');
}

export function restoreHostedAccount(): Promise<AccountOutput> {
  return invoke<AccountOutput>('e2ee_hosted_restore_account');
}

/** Removes a row of Devices & access (`accessList`); this computer's own row signs it out. */
export function revokeHostedSession(sessionId: string): Promise<RevokeOutcomeOutput> {
  return invoke<RevokeOutcomeOutput>('e2ee_hosted_revoke_session', { sessionId });
}

/** Stops every wait asked for so far; see `HostedSetup::cancel_wait`. */
export function cancelHostedWait(): Promise<void> {
  return invoke<void>('e2ee_hosted_cancel_wait');
}

export function hostedBillingStatus(): Promise<BillingStatusOutput> {
  return invoke<BillingStatusOutput>('e2ee_hosted_billing_status');
}

/** The web checkout URL. Rejects with `alreadySubscribed` when entitled. */
export function beginHostedCheckout(): Promise<string> {
  return invoke<string>('e2ee_hosted_begin_checkout');
}

/** A fresh one-shot customer-portal URL, minted per press. */
export function hostedBillingPortal(): Promise<string> {
  return invoke<string>('e2ee_hosted_billing_portal');
}

export function awaitHostedEntitled(): Promise<EntitlementOutcomeOutput> {
  return invoke<EntitlementOutcomeOutput>('e2ee_hosted_await_entitled');
}

/**
 * Which screen the wizard is on, derived by Rust from server facts and this
 * device's secret store. Safe as the first call on a cold start.
 */
export function hostedCurrentStep(serverUrl?: string): Promise<SetupStepOutput> {
  return invoke<SetupStepOutput>('e2ee_hosted_current_step', { serverUrl: serverUrl ?? null });
}

/**
 * Creates the vault. Answers nothing: the step becomes `saveRecoveryKey`, and
 * the save screen reads the key with `recoveryKeyToSave`. A second call is
 * refused.
 */
export function createHostedVault(): Promise<void> {
  return invoke<void>('e2ee_hosted_create_vault');
}

export function unlockWithRecoveryKey(typed: string): Promise<void> {
  return invoke<void>('e2ee_hosted_unlock_with_recovery_key', { typed });
}

/**
 * Issues a new recovery key, from the account card. **The old key stops
 * working.** The step becomes `saveRecoveryKey` with `replacesOld` set.
 *
 * Rejects with `vaultKeyChangedElsewhere` when another device re-wrapped in
 * between. Nothing was overwritten; calling this again lands.
 */
export function newRecoveryKey(): Promise<void> {
  return invoke<void>('e2ee_hosted_new_recovery_key');
}

/**
 * The recovery key this device issued and the person has not yet confirmed
 * saving, read from the secret store; `null` when there is none. The caller
 * shows it and keeps no copy.
 */
export function recoveryKeyToSave(): Promise<RecoveryKeyToSaveOutput | null> {
  return invoke<RecoveryKeyToSaveOutput | null>('e2ee_hosted_recovery_key_to_save');
}

/** "I saved my recovery key". After it nothing can show the key again. */
export function confirmRecoveryKeySaved(): Promise<void> {
  return invoke<void>('e2ee_hosted_confirm_recovery_key_saved');
}

/**
 * Whether a recovery key is waiting to be confirmed saved, read locally with
 * no request — what a cold start asks to bring the save screen back.
 */
export function hasUnsavedRecoveryKey(serverUrl?: string): Promise<boolean> {
  return invoke<boolean>('e2ee_hosted_has_unsaved_recovery_key', {
    serverUrl: serverUrl ?? null,
  });
}

/**
 * Opens a pairing and returns the code for this device to show as a QR.
 *
 * Called on the **new** device — the one with no vault key. Start
 * `awaitPairing()` as soon as the code is on screen. The one-time keypair's
 * private half never leaves Rust.
 *
 * `deviceName` is what the other device's confirmation sheet will say. Left
 * out, Rust uses this computer's own name, which is the only thing the desktop
 * frontend could ask for anyway.
 */
export function beginPairing(deviceName?: string): Promise<PairingCodeOutput> {
  return invoke<PairingCodeOutput>('e2ee_hosted_begin_pairing', {
    deviceName: deviceName ?? null,
  });
}

/**
 * Reads a scanned pairing code, on the **unlocked** device. Parsing only:
 * nothing is sent and no vault key is touched, so a wrong scan costs a message.
 *
 * Rust keeps the scan. What comes back is the name for the confirmation sheet
 * and nothing else — there is no pairing id or public key on this side to post
 * a vault key to, which is what makes the sheet a real gate.
 */
export function completePairing(scanned: string): Promise<ScannedPairingOutput> {
  return invoke<ScannedPairingOutput>('e2ee_hosted_complete_pairing', { scanned });
}

/** The confirm step: seals the vault key to the held scan and posts it. */
export function confirmPairing(): Promise<void> {
  return invoke<void>('e2ee_hosted_confirm_pairing');
}

/**
 * Waits on the **new** device for the other one to answer, then keeps the key.
 * `paired` means the vault is unlocked; `cancelHostedWait()` ends the wait.
 */
export function awaitPairing(): Promise<PairingOutcomeOutput> {
  return invoke<PairingOutcomeOutput>('e2ee_hosted_await_pairing');
}

/**
 * Hands this vault's hosted secrets to the sync engine, so a cycle can run.
 * The step after the wizard reaches `ready`, whichever door got it there.
 * Safe to call again — it rebuilds the session from the same two secrets.
 */
export function connectHostedSync(serverUrl?: string): Promise<void> {
  return invoke<void>('e2ee_hosted_connect', { serverUrl: serverUrl ?? null });
}

/**
 * Whether this vault has hosted secrets to resume, read from the OS secret
 * store with no network call. What boot asks before deciding to connect —
 * `hostedCurrentStep` asks the server, so offline it cannot answer this.
 */
export function hasHostedSavedVault(serverUrl?: string): Promise<boolean> {
  return invoke<boolean>('e2ee_hosted_has_saved_vault', { serverUrl: serverUrl ?? null });
}

/**
 * Revokes the session, forgets key and token, and demotes sync state. Answers
 * with the page that signs the browser out of the FUTO account as well.
 */
export function hostedSignOut(serverUrl?: string): Promise<string> {
  return invoke<string>('e2ee_hosted_sign_out', { serverUrl: serverUrl ?? null });
}

/**
 * Whether this vault holds any part of a hosted vault — key, account, session
 * or refresh token — read locally. The sign-in screen offers "Forget this
 * vault" only when it does.
 */
export function hostedHoldsVault(serverUrl?: string): Promise<boolean> {
  return invoke<boolean>('e2ee_hosted_holds_vault', { serverUrl: serverUrl ?? null });
}

/**
 * "Forget this vault": Rust's one sequence that forgets this vault's hosted
 * key, its account and every token, and demotes sync state. The notes stay.
 * How a revoked device signs in to another account.
 */
export function hostedForgetVault(serverUrl?: string): Promise<void> {
  return invoke<void>('e2ee_hosted_forget_vault', { serverUrl: serverUrl ?? null });
}
