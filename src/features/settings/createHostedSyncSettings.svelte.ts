import {
  awaitHostedEntitled,
  awaitHostedSignIn,
  beginHostedCheckout,
  beginHostedSignIn,
  cancelHostedSignIn,
  cancelHostedWait,
  changeVaultPassword,
  chooseHostedRegion,
  createHostedVault,
  debugFinishHostedSignIn,
  deleteHostedAccount,
  hostedAccount,
  hostedBillingPortal,
  hostedBillingStatus,
  hostedCurrentStep,
  hostedForgetVault,
  hostedHoldsVault,
  hostedRegions,
  hostedServerUrl,
  hostedSessions,
  hostedSignOut,
  minVaultPasswordLength,
  newRecoveryKey,
  probeSignInFlow,
  restoreHostedAccount,
  resumeHostedSignIn,
  revokeHostedSession,
  saveTextFile,
  unlockWithRecoveryKey,
  unlockWithVaultPassword,
  type AccountOutput,
  type BillingStatusOutput,
  type DeviceSessionOutput,
  type RegionOutput,
  type ReturnPageInput,
} from '$lib/platform/tauri';
import { recordPuppetCopy } from '$app/puppet/puppetRegistry';
import { getPlatformFS } from '$lib/platform';
import { openExternalUrl } from '$lib/platform/openExternalUrl';
import { requestSync } from '$features/sync/autoSync';
import { hostedBanner } from '$features/sync/hostedBanner';
import { currentWriteRefusal } from '$features/sync/hostedWriteRefusal.svelte';
import { hostedErrorMessage, hostedErrorVariant } from '$features/sync/hostedSyncErrors';
import { connectHostedE2ee, forgetHostedE2ee } from '$features/sync/syncServiceE2ee';
import { confirmDialog } from '$shared/dialogs/confirmDialog';
import { showGlobalToast } from '$shared/notifications/toastBus.svelte';
import {
  desktopLocalization,
  localizedText,
  resolveLocalizedMessage,
  type LocalizedMessage,
} from '$shared/localization';

import { HostedPairing } from './hostedPairing.svelte';
import {
  SCREEN_FOR_STEP,
  type HostedBanner,
  type HostedScreen,
  type HostedSyncSettings,
  type HostedWait,
  type PairingState,
  type UnlockDoor,
} from './hostedSyncScreens';

export type {
  HostedBanner,
  HostedScreen,
  HostedSyncSettings,
  HostedWait,
  PairingState,
  UnlockDoor,
} from './hostedSyncScreens';

/** The file a person saves their recovery key into. */
const RECOVERY_KEY_FILENAME = 'futo-notes-recovery-key.txt';

/** What the browser shows when it comes back to this app, in its language. */
function returnPage(): ReturnPageInput {
  return {
    lang: desktopLocalization.effectiveLanguage.tag,
    title: localizedText('sync.hosted.signIn.returnPage.title'),
    body: localizedText('sync.hosted.signIn.returnPage.body'),
  };
}

class HostedSyncSettingsState implements HostedSyncSettings {
  screen = $state<HostedScreen>('loading');
  busy = $state(false);
  waiting = $state<HostedWait>(null);
  /** Where sign-in will happen, so a debug override is never invisible. */
  serverUrl = $state('');
  billing = $state<BillingStatusOutput | null>(null);
  account = $state<AccountOutput | null>(null);
  devices = $state<DeviceSessionOutput[] | null>(null);
  regions = $state<RegionOutput[]>([]);
  purgeAt = $state<string | null>(null);
  holdsVault = $state(false);
  minVaultPasswordLength = $state(12);
  recoveryKeySaved = $state(false);
  unlockDoor = $state<UnlockDoor>('vaultPassword');
  selfHostedOpen = $state(false);

  // The recovery key is the one value here that must not outlive its screen:
  // nothing persists it, nothing else reads it, and `continueAfterRecoveryKey`
  // is the only thing that clears it. Rust hands it over once and keeps no
  // copy, so once this is null there is no way to show it again.
  #recoveryKey = $state<string | null>(null);
  #recoveryKeyReplaced = $state(false);
  #error = $state<LocalizedMessage | null>(null);

  #pairingFlow = new HostedPairing();

  // The first sync runs once per arrival at a set-up, unlocked vault — not
  // once per `current_step` read, which happens several times per wizard.
  // Signing out, and a pending deletion that stopped sync, clear it, because
  // getting back is a new arrival.
  #startedSyncing = false;

  /** The step settling the sign-in the browser is open for, so the test
      sign-in can wait for the screen it leads to. */
  #signingIn: Promise<void> | null = null;

  get recoveryKey(): string | null {
    return this.#recoveryKey;
  }

  get recoveryKeyReplaced(): boolean {
    return this.#recoveryKeyReplaced;
  }

  get pairing(): PairingState {
    return this.#pairingFlow.state;
  }

  get pairingPayload(): string | null {
    return this.#pairingFlow.payload;
  }

  get pairingExpiresAt(): string | null {
    return this.#pairingFlow.expiresAt;
  }

  get email(): string {
    return this.account?.email ?? '';
  }

  get error(): string {
    return this.#error ? resolveLocalizedMessage(this.#error) : '';
  }

  get banner(): HostedBanner {
    // The last cycle's own refusal, which arrives the moment a refused cycle
    // ends, whether or not anyone was looking at Settings.
    return hostedBanner(this.screen === 'account', currentWriteRefusal());
  }

  async load(): Promise<void> {
    await this.#step(async () => {
      this.serverUrl = await hostedServerUrl();
      const flow = await probeSignInFlow(this.serverUrl);
      if (flow.kind !== 'hosted') {
        // An old deployment, or the hosted name not pointed at one yet. Saying
        // so beats opening a browser onto a route that is not there.
        this.screen = 'unavailable';
        return;
      }
      this.minVaultPasswordLength = await minVaultPasswordLength();
      await this.#readStep();
    });
    // A sign-in begun before the app last quit, its browser maybe still open:
    // listen where it will come back, rather than make the person start over.
    if (this.screen === 'signIn' && (await resumeHostedSignIn(returnPage()).catch(() => false))) {
      await this.#settleSignIn('signIn', false);
    }
  }

  async signIn(): Promise<void> {
    await this.#settleSignIn('signIn', true);
  }

  async finishTestSignIn(sub: string, email?: string): Promise<void> {
    const settling = this.#signingIn;
    await debugFinishHostedSignIn(sub, email);
    await settling;
  }

  async cancelWaiting(): Promise<void> {
    if (this.waiting === 'signIn' || this.waiting === 'reauthenticate') {
      await cancelHostedSignIn();
    }
    await cancelHostedWait();
    this.waiting = null;
  }

  async chooseRegion(regionId: string): Promise<void> {
    await this.#step(async () => {
      await chooseHostedRegion(regionId);
      await this.#readStep();
    });
  }

  async subscribe(): Promise<void> {
    await this.#step(async () => {
      let url: string;
      try {
        url = await beginHostedCheckout();
      } catch (error) {
        if (hostedErrorVariant(error)?.kind !== 'alreadySubscribed') throw error;
        await this.#afterEntitled();
        return;
      }
      openExternalUrl(url);
      this.waiting = 'checkout';
      const outcome = await awaitHostedEntitled();
      this.waiting = null;
      if (outcome.kind === 'cancelled') return;
      if (outcome.kind === 'gaveUp') {
        this.billing = outcome.status;
        this.#error = { path: 'sync.hosted.errors.checkoutGaveUp' };
        return;
      }
      await this.#afterEntitled();
    });
  }

  async createVault(vaultPassword: string): Promise<void> {
    await this.#step(async () => {
      this.#recoveryKey = await createHostedVault(vaultPassword);
      this.#recoveryKeyReplaced = false;
      this.recoveryKeySaved = false;
      this.screen = 'recoveryKey';
    });
  }

  async copyRecoveryKey(): Promise<void> {
    const key = this.#recoveryKey;
    if (!key) return;
    await this.#step(async () => {
      await (await getPlatformFS()).writeClipboardText(key);
      recordPuppetCopy(key);
      showGlobalToast({ path: 'sync.hosted.recoveryKey.copied' });
    });
  }

  async saveRecoveryKeyToFile(path?: string): Promise<void> {
    const key = this.#recoveryKey;
    if (!key) return;
    await this.#step(async () => {
      // The key alone, so the saved file pastes straight back into the unlock
      // field. The filename carries the explanation instead.
      const written = await saveTextFile({
        suggestedName: RECOVERY_KEY_FILENAME,
        filterName: localizedText('sync.hosted.recoveryKey.fileFilterName'),
        extensions: ['txt'],
        contents: `${key}\n`,
        ...(path === undefined ? {} : { path }),
      });
      if (written) showGlobalToast({ path: 'sync.hosted.recoveryKey.saved' });
    });
  }

  async continueAfterRecoveryKey(): Promise<void> {
    this.#recoveryKey = null;
    this.#recoveryKeyReplaced = false;
    this.recoveryKeySaved = false;
    await this.#step(() => this.#readStep());
  }

  async unlockWithPassword(vaultPassword: string): Promise<void> {
    await this.#step(async () => {
      await unlockWithVaultPassword(vaultPassword);
      await this.#readStep();
    });
  }

  async unlockWithRecoveryKey(typed: string): Promise<void> {
    await this.#step(async () => {
      await unlockWithRecoveryKey(typed);
      await this.#readStep();
    });
  }

  /** See `HostedPairing.show`; one step, like every other. */
  async showPairingCode(): Promise<void> {
    await this.#step(() => this.#pairingFlow.show(() => this.#readStep()));
  }

  async cancelPairing(): Promise<void> {
    await this.#pairingFlow.cancel();
  }

  /**
   * Opens the new-password screen. No round trip and no current secret asked:
   * this device holds the vault key already, and a device paired by QR never
   * knew the old password (ADR 0014, decision 11).
   */
  beginChangeVaultPassword(): void {
    this.screen = 'changeVaultPassword';
  }

  /**
   * Re-wraps the password envelope and goes back to the account card.
   *
   * Rust re-wraps the same vault key, so every other device carries on with
   * what it already holds and is never told anything happened. A
   * `vaultKeyChangedElsewhere` rejection leaves the screen where it is with
   * that sentence on it, because pressing the button again is the whole
   * remedy.
   */
  async changeVaultPassword(newPassword: string): Promise<void> {
    await this.#step(async () => {
      await changeVaultPassword(newPassword);
      showGlobalToast({ path: 'sync.hosted.vaultPassword.change.changed' });
      await this.#readStep();
    });
  }

  /**
   * Issues a new recovery key and shows it on the same save screen the wizard
   * uses — the old one has stopped working by the time it appears.
   */
  async newRecoveryKey(): Promise<void> {
    await this.#step(async () => {
      this.#recoveryKey = await newRecoveryKey();
      this.#recoveryKeyReplaced = true;
      this.recoveryKeySaved = false;
      this.screen = 'recoveryKey';
    });
  }

  /** Leaves an account-card detour without doing anything. */
  async backToAccount(): Promise<void> {
    await this.#step(() => this.#readStep());
  }

  /**
   * The web portal for a web subscription. A store subscription is managed in
   * its store, which the card says in words instead of offering this; a
   * `managedByStore` answer means the source changed since the card was read.
   */
  async manageSubscription(): Promise<void> {
    await this.#step(async () => {
      try {
        openExternalUrl(await hostedBillingPortal());
      } catch (error) {
        if (hostedErrorVariant(error)?.kind !== 'managedByStore') throw error;
        await this.#readStep();
      }
    });
  }

  /**
   * Schedules the account's deletion, after asking. The server wants a sign-in
   * from the last ten minutes; without one it answers
   * `reauthenticationRequired`, and the person signs in again in the browser
   * (with credentials asked for again) before the deletion is sent once more.
   */
  async deleteAccount(): Promise<void> {
    const confirmed = await confirmDialog(
      localizedText('sync.hosted.account.delete.confirmationBody'),
      {
        title: localizedText('sync.hosted.account.delete.confirmationTitle'),
        kind: 'warning',
        confirmLabelKey: 'sync.hosted.account.delete.confirmAction',
      },
    );
    if (!confirmed) return;
    await this.#step(async () => {
      try {
        await deleteHostedAccount();
      } catch (error) {
        if (hostedErrorVariant(error)?.kind !== 'reauthenticationRequired') throw error;
        if (!(await this.#signInAgain())) return;
        await deleteHostedAccount();
      }
      await this.#readStep();
    });
  }

  /** Cancels the scheduled deletion and goes back to syncing. */
  async restoreAccount(): Promise<void> {
    await this.#step(async () => {
      await restoreHostedAccount();
      await this.#readStep();
    });
  }

  async revokeDevice(sessionId: string): Promise<void> {
    const device = this.devices?.find((session) => session.id === sessionId);
    if (!device) return;
    const name = device.deviceName ?? device.userAgent;
    const confirmed = await confirmDialog(
      device.current
        ? localizedText('sync.hosted.devices.revokeThis.confirmationBody')
        : localizedText('sync.hosted.devices.revoke.confirmationBody', { device: name }),
      {
        title: localizedText('sync.hosted.devices.revoke.confirmationTitle'),
        kind: 'warning',
        confirmLabelKey: 'sync.hosted.devices.revoke.action',
      },
    );
    if (!confirmed) return;
    await this.#step(async () => {
      const outcome = await revokeHostedSession(sessionId);
      if (outcome.kind === 'signedOut') {
        await this.#signedOut();
        return;
      }
      this.devices = await hostedSessions();
    });
  }

  async signOut(): Promise<void> {
    const confirmed = await confirmDialog(localizedText('sync.hosted.signOut.confirmationBody'), {
      title: localizedText('sync.hosted.signOut.confirmationTitle'),
      kind: 'warning',
    });
    if (!confirmed) return;
    await this.#step(async () => {
      await hostedSignOut();
      await this.#signedOut();
    });
  }

  /**
   * "Forget this vault", from the sign-in screen, after asking. Rust forgets
   * the vault key, the account it belongs to and every token in one sequence
   * and demotes sync state; the notes on disk stay. It is how a device revoked
   * from another one — which keeps its key, and so refuses any other account —
   * signs in to a different account.
   */
  async forgetVault(): Promise<void> {
    const confirmed = await confirmDialog(
      localizedText('sync.hosted.signIn.forgetVault.confirmationBody'),
      {
        title: localizedText('sync.hosted.signIn.forgetVault.confirmationTitle'),
        kind: 'warning',
        confirmLabelKey: 'sync.hosted.signIn.forgetVault.confirmAction',
      },
    );
    if (!confirmed) return;
    await this.#step(async () => {
      await hostedForgetVault();
      await this.#signedOut();
    });
  }

  /** What this side forgets once Rust has signed this device out. */
  async #signedOut(): Promise<void> {
    await forgetHostedE2ee();
    this.#recoveryKey = null;
    this.#recoveryKeyReplaced = false;
    this.#startedSyncing = false;
    this.#pairingFlow.reset();
    await this.#readStep();
  }

  /**
   * Opens the browser on a sign-in and waits for it to come back, as one
   * step. `open` is false for a sign-in resumed after a restart, whose browser
   * is already open.
   */
  async #settleSignIn(wait: 'signIn', open: boolean): Promise<void> {
    const settling = this.#step(async () => {
      if (open) openExternalUrl(await beginHostedSignIn(returnPage()));
      this.waiting = wait;
      const outcome = await awaitHostedSignIn();
      this.waiting = null;
      if (outcome.kind === 'timedOut') {
        this.#error = { path: 'sync.hosted.errors.signInTimedOut' };
        return;
      }
      if (outcome.kind === 'signedIn') await this.#readStep();
    });
    this.#signingIn = settling;
    try {
      await settling;
    } finally {
      if (this.#signingIn === settling) this.#signingIn = null;
    }
  }

  /**
   * The sign-in that proves a person is here before their account is deleted.
   * Runs inside the delete's own step. A sign-in replaces this device's
   * session and signs the old one out, so sync is handed the new one at once.
   */
  async #signInAgain(): Promise<boolean> {
    const done = (async () => {
      openExternalUrl(await beginHostedSignIn(returnPage(), true));
      this.waiting = 'reauthenticate';
      const outcome = await awaitHostedSignIn();
      this.waiting = null;
      if (outcome.kind === 'timedOut') {
        this.#error = { path: 'sync.hosted.errors.signInTimedOut' };
      }
      if (outcome.kind !== 'signedIn') return false;
      if (this.#startedSyncing) await connectHostedE2ee();
      return true;
    })();
    this.#signingIn = done.then(() => undefined);
    try {
      return await done;
    } finally {
      this.#signingIn = null;
    }
  }

  /**
   * After a checkout, from the wizard or from the paused-sync banner: read the
   * step again, and run a cycle, so the writes the lapse held back go up and
   * the banner they raised clears on its own.
   */
  async #afterEntitled(): Promise<void> {
    await this.#readStep();
    if (this.screen === 'account') await requestSync();
  }

  /**
   * Asks Rust which screen we are on, and reads what that screen needs.
   *
   * This is the ONLY thing that decides the wizard's position. Nothing here
   * remembers a step, which is what makes quitting halfway and reopening land
   * on the right screen rather than on a saved cursor that can disagree with
   * the server (ADR 0014, decision 3).
   */
  async #readStep(): Promise<void> {
    const current = await hostedCurrentStep();
    this.purgeAt = current.kind === 'pendingDeletion' ? current.purgeAt : null;
    if (current.kind === 'signIn') {
      this.account = null;
      this.billing = null;
      this.devices = null;
      this.holdsVault = await hostedHoldsVault();
      this.screen = 'signIn';
      return;
    }
    if (current.kind === 'chooseRegion') this.regions = await hostedRegions();
    this.account = await hostedAccount();
    this.billing = await hostedBillingStatus();
    this.screen = SCREEN_FOR_STEP[current.kind];
    if (current.kind === 'pendingDeletion') {
      // Sync stopped on the deletion's refusal; restoring is a new arrival.
      this.#startedSyncing = false;
      this.devices = null;
      return;
    }
    if (current.kind === 'ready') {
      this.devices = await hostedSessions();
      await this.#startSyncing();
    }
  }

  /**
   * Turns a set-up, unlocked vault into a running sync.
   *
   * This is the end of the wizard doing what the wizard is for: Rust hands the
   * vault key and the session token it already holds to the sync engine, and
   * then the ordinary sync path runs a cycle — the same `requestSync` a
   * self-hosted connect and every later auto-sync go through, not a second
   * one written for hosted.
   *
   * Once per arrival. A failure puts that back, so reopening this screen tries
   * again rather than leaving a set-up vault that never syncs.
   */
  async #startSyncing(): Promise<void> {
    if (this.#startedSyncing) return;
    this.#startedSyncing = true;
    try {
      await connectHostedE2ee();
      await requestSync();
    } catch (cause) {
      this.#startedSyncing = false;
      throw cause;
    }
  }

  /**
   * Runs one step, reporting whatever it fails with as a sentence. Nothing
   * else here catches, so no failure can leave the section busy forever.
   */
  async #step(work: () => Promise<void>): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.#error = null;
    try {
      await work();
    } catch (cause) {
      console.warn('[hosted] step failed', cause);
      this.#error = hostedErrorMessage(cause);
    } finally {
      this.busy = false;
      this.waiting = null;
    }
  }
}

export function createHostedSyncSettings(): HostedSyncSettings {
  return new HostedSyncSettingsState();
}
