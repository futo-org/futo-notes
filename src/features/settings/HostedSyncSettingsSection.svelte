<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedText } from '$shared/localization';

  import type { HostedSyncSettings, UnlockDoor } from './hostedSyncScreens';
  import type { SyncSettings } from './createSyncSettings.svelte';
  import SyncSettingsSection from './SyncSettingsSection.svelte';
  import ServerAccessGroups from './agentPairing/ServerAccessGroups.svelte';
  import HostedAccountCard from './hosted/HostedAccountCard.svelte';
  import PendingDeletionStep from './hosted/PendingDeletionStep.svelte';
  import RecoveryKeyStep from './hosted/RecoveryKeyStep.svelte';
  import RegionStep from './hosted/RegionStep.svelte';
  import UnlockStep from './hosted/UnlockStep.svelte';
  import VaultPasswordStep from './hosted/VaultPasswordStep.svelte';

  interface Props {
    hosted: HostedSyncSettings;
    /** Today's self-hosted settings, rendered unchanged behind the disclosure. */
    sync: SyncSettings;
    backgroundError: boolean;
    backgroundErrorMessage: string;
    reconnecting: boolean;
  }

  let { hosted, sync, backgroundError, backgroundErrorMessage, reconnecting }: Props = $props();

  /**
   * "Use my own server" belongs to someone who has not set hosted sync up.
   * The account card hides it, and so do the two detours off it — changing the
   * vault password, and the replacement recovery key — because a person there
   * is signed in and syncing, not choosing a server.
   */
  const settingUp = $derived(
    hosted.screen !== 'account' &&
      hosted.screen !== 'pendingDeletion' &&
      hosted.screen !== 'changeVaultPassword' &&
      !(hosted.screen === 'recoveryKey' && hosted.recoveryKeyReplaced),
  );

  /**
   * Leaving the scan door stops waiting on the code it was showing. Without
   * this, walking away to type a vault password would leave a poll running
   * against a code nobody is looking at.
   */
  function chooseDoor(door: UnlockDoor): void {
    if (door !== 'scan' && hosted.pairing !== 'idle') void hosted.cancelPairing();
    hosted.unlockDoor = door;
  }

  /** What a disabled button says to a verb. */
  const unlessBusy = (act: () => Promise<void>) => () =>
    hosted.busy ? puppetRefusal(409, 'hosted sync is busy') : act();

  /** The browser is open on a sign-in: the first one, or the one that
      confirms an account deletion. */
  const waitingOnSignIn = $derived(
    hosted.waiting === 'signIn' || hosted.waiting === 'reauthenticate',
  );

  // The steps' own controls are verbs in their components; these are the section's.
  $effect(() =>
    registerPuppetVerbs(() => [
      ...(hosted.screen === 'signIn'
        ? [
            puppetVerb(
              'StartSignIn',
              {},
              unlessBusy(() => hosted.signIn()),
              { controls: ['sync.hosted.signIn.button'] },
            ),
          ]
        : []),
      ...(hosted.screen === 'signIn' && hosted.holdsVault
        ? [
            puppetVerb(
              'ForgetVault',
              ANSWER_PARAM,
              () =>
                hosted.busy
                  ? puppetRefusal(409, 'hosted sync is busy')
                  : throughConfirmation(() => hosted.forgetVault()),
              { controls: ['sync.hosted.signIn.forgetVault.button'] },
            ),
          ]
        : []),
      // Debug builds only, like every verb: a whole sign-in as the hosted test
      // stack's user `sub`, the browser's half done against its mock identity
      // provider, which Puppet cannot drive. Begins one when none is waiting.
      // Rust refuses it against anything but a local stack, and in a release
      // build.
      ...(hosted.screen === 'signIn' || waitingOnSignIn
        ? [
            puppetVerb(
              'DebugSignIn',
              { sub: 'string', email: 'string?' },
              (args) => hosted.debugSignIn(args.sub as string, args.email as string | undefined),
              { convenience: true },
            ),
          ]
        : []),
      ...((hosted.screen === 'subscribe' && hosted.billing?.webCheckout) ||
      hosted.banner === 'syncPaused'
        ? [
            puppetVerb(
              'Subscribe',
              {},
              unlessBusy(() => hosted.subscribe()),
              {
                controls: ['sync.hosted.subscribe.button', 'sync.hosted.banner.syncPaused.action'],
              },
            ),
          ]
        : []),
      ...(hosted.waiting
        ? [
            puppetVerb('CancelWaitingForBrowser', {}, () => hosted.cancelWaiting(), {
              controls: ['sync.hosted.cancel'],
            }),
          ]
        : []),
      ...(settingUp
        ? [
            puppetVerb(
              'ToggleOwnServer',
              {},
              () => {
                hosted.selfHostedOpen = !hosted.selfHostedOpen;
              },
              { controls: ['sync.hosted.useMyOwnServer'] },
            ),
          ]
        : []),
    ]),
  );
</script>

<section class="settings-section">
  <h3 class="settings-section-title">{localizedText('settings.sections.sync')}</h3>
  <div class="settings-card">
    {#if hosted.error}
      <p class="hosted-error" role="alert">{hosted.error}</p>
    {/if}

    {#if hosted.banner === 'syncPaused'}
      <div class="hosted-banner">
        <p class="hosted-banner-title">{localizedText('sync.hosted.banner.syncPaused.title')}</p>
        <p class="hosted-banner-body">{localizedText('sync.hosted.banner.syncPaused.body')}</p>
        <div class="settings-actions">
          <button
            class="settings-btn settings-btn-inline"
            onclick={() => void hosted.subscribe()}
            disabled={hosted.busy}
          >
            {localizedText('sync.hosted.banner.syncPaused.action')}
          </button>
        </div>
      </div>
    {/if}

    <!-- Which screen this is comes from Rust's `current_step`, never from a
         position kept here, which is what makes quitting mid-wizard and
         reopening land on the right step. -->
    {#if hosted.screen === 'loading'}
      <p class="settings-btn-desc settings-hint">{localizedText('sync.hosted.loading')}</p>
    {:else if hosted.screen === 'unavailable'}
      <p class="settings-btn-desc settings-hint">{localizedText('sync.hosted.unavailable')}</p>
    {:else if hosted.screen === 'signIn'}
      <p class="hosted-title">{localizedText('sync.hosted.signIn.title')}</p>
      <p class="hosted-body">{localizedText('sync.hosted.signIn.body')}</p>
      <div class="settings-actions">
        <button
          class="settings-btn settings-btn-inline"
          onclick={() => void hosted.signIn()}
          disabled={hosted.busy}
        >
          {localizedText('sync.hosted.signIn.button')}
        </button>
      </div>
      <p class="settings-btn-desc settings-hint">
        {localizedText('sync.hosted.signIn.serverLine', { server: hosted.serverUrl })}
      </p>
      {#if hosted.holdsVault}
        <!-- A device signed out from elsewhere still holds its vault key, which
             pins it to that account. Forgetting it is how it changes accounts. -->
        <p class="settings-btn-desc settings-hint">
          {localizedText('sync.hosted.signIn.forgetVault.body')}
        </p>
        <div class="settings-actions">
          <button
            class="settings-btn settings-btn-inline"
            onclick={() => void hosted.forgetVault()}
            disabled={hosted.busy}
          >
            {localizedText('sync.hosted.signIn.forgetVault.button')}
          </button>
        </div>
      {/if}
    {:else if hosted.screen === 'chooseRegion'}
      <RegionStep
        regions={hosted.regions}
        busy={hosted.busy}
        onchoose={(regionId) => hosted.chooseRegion(regionId)}
      />
    {:else if hosted.screen === 'pendingDeletion'}
      <PendingDeletionStep
        email={hosted.email}
        purgeAt={hosted.purgeAt}
        busy={hosted.busy}
        onrestore={() => hosted.restoreAccount()}
      />
    {:else if hosted.screen === 'subscribe'}
      <p class="hosted-title">{localizedText('sync.hosted.subscribe.title')}</p>
      <!-- How this build may sell is Rust's `hosted_purchase_surface`: desktop
           links out to the web checkout, when the deployment has one. -->
      {#if hosted.billing?.webCheckout}
        <p class="hosted-body">{localizedText('sync.hosted.subscribe.body')}</p>
        <div class="settings-actions">
          <button
            class="settings-btn settings-btn-inline"
            onclick={() => void hosted.subscribe()}
            disabled={hosted.busy}
          >
            {localizedText('sync.hosted.subscribe.button')}
          </button>
        </div>
      {:else}
        <p class="hosted-body">{localizedText('sync.hosted.subscribe.unavailable')}</p>
      {/if}
    {:else if hosted.screen === 'createVault'}
      <VaultPasswordStep
        purpose="create"
        minimumLength={hosted.minVaultPasswordLength}
        busy={hosted.busy}
        onsubmit={(vaultPassword) => hosted.createVault(vaultPassword)}
      />
    {:else if hosted.screen === 'changeVaultPassword'}
      <!-- The same screen, asking for no current secret: this device holds
           the vault key, and one paired by QR never knew the old password. -->
      <VaultPasswordStep
        purpose="change"
        minimumLength={hosted.minVaultPasswordLength}
        busy={hosted.busy}
        onsubmit={(vaultPassword) => hosted.changeVaultPassword(vaultPassword)}
        oncancel={() => hosted.backToAccount()}
      />
    {:else if hosted.screen === 'recoveryKey' && hosted.recoveryKey}
      <RecoveryKeyStep
        recoveryKey={hosted.recoveryKey}
        replaced={hosted.recoveryKeyReplaced}
        saved={hosted.recoveryKeySaved}
        busy={hosted.busy}
        onsavedchange={(saved) => (hosted.recoveryKeySaved = saved)}
        oncopy={() => hosted.copyRecoveryKey()}
        onsavefile={(path) => hosted.saveRecoveryKeyToFile(path)}
        oncontinue={() => hosted.continueAfterRecoveryKey()}
      />
    {:else if hosted.screen === 'unlock'}
      <UnlockStep
        door={hosted.unlockDoor}
        busy={hosted.busy}
        pairing={hosted.pairing}
        pairingPayload={hosted.pairingPayload}
        pairingExpiresAt={hosted.pairingExpiresAt}
        ondoor={chooseDoor}
        onvaultpassword={(vaultPassword) => hosted.unlockWithPassword(vaultPassword)}
        onrecoverykey={(typed) => hosted.unlockWithRecoveryKey(typed)}
        onshowpairingcode={() => hosted.showPairingCode()}
        oncancelpairing={() => hosted.cancelPairing()}
      />
    {:else if hosted.screen === 'account'}
      <HostedAccountCard
        account={hosted.account}
        billing={hosted.billing}
        busy={hosted.busy}
        serverUrl={hosted.serverUrl}
        onmanage={() => hosted.manageSubscription()}
        onmanageaccount={() => hosted.manageFutoAccount()}
        onchangevaultpassword={() => hosted.beginChangeVaultPassword()}
        onnewrecoverykey={() => hosted.newRecoveryKey()}
        ondeleteaccount={() => hosted.deleteAccount()}
        onsignout={() => hosted.signOut()}
      />
    {/if}

    <!-- A browser window is open and Rust is waiting for its outcome. -->
    {#if hosted.waiting}
      <p class="settings-btn-desc settings-hint" role="status">
        {hosted.waiting === 'signIn'
          ? localizedText('sync.hosted.signIn.waiting')
          : hosted.waiting === 'reauthenticate'
            ? localizedText('sync.hosted.account.delete.reauthenticating')
            : localizedText('sync.hosted.subscribe.waiting')}
      </p>
      <button class="settings-link-btn" onclick={() => void hosted.cancelWaiting()}>
        {localizedText('sync.hosted.cancel')}
      </button>
    {/if}
    <!-- Said once: the disclosed self-hosted section below says it when open. -->
    {#if sync.secretsInFile && !(settingUp && hosted.selfHostedOpen)}
      <p class="settings-btn-desc settings-hint">{localizedText('sync.secretsInFile')}</p>
    {/if}
  </div>
</section>

<!-- Pair a device or agent and Devices & access: the account card's one list of devices (it
     replaces the old signed-in devices list), the same dialogs as a self-hosted server. -->
{#if hosted.screen === 'account'}
  {#key hosted.serverUrl}
    <ServerAccessGroups
      serverUrl={hosted.serverUrl}
      hosted={{
        revokeSession: (sessionId) => hosted.revokeSession(sessionId),
        sessionRefused: () => void hosted.sessionRefused(),
      }}
    />
  {/key}
{/if}

<!-- Self-hosting is unchanged and stays available: this is literally the
     screen the flag-off build renders, disclosed rather than reimplemented
     (parent spec user story 34). -->
{#if settingUp}
  <button
    class="settings-link-btn"
    aria-expanded={hosted.selfHostedOpen}
    onclick={() => (hosted.selfHostedOpen = !hosted.selfHostedOpen)}
  >
    {localizedText('sync.hosted.useMyOwnServer')}
  </button>
  {#if hosted.selfHostedOpen}
    <SyncSettingsSection {sync} {backgroundError} {backgroundErrorMessage} {reconnecting} />
  {/if}
{/if}
