<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import {
    hostedWebsiteName,
    subscriptionSourceMessage,
    subscriptionStateMessage,
  } from '$features/sync/subscriptionState';
  import type {
    AccountOutput,
    BillingStatusOutput,
    DeviceSessionOutput,
  } from '$features/sync/syncContract.generated';
  import {
    localizedFileSize,
    localizedRelativeTime,
    localizedText,
    resolveLocalizedMessage,
  } from '$shared/localization';

  interface Props {
    account: AccountOutput | null;
    billing: BillingStatusOutput | null;
    /** `null` until read. */
    devices: DeviceSessionOutput[] | null;
    busy: boolean;
    /** The hosted server, named in words where the portal may not be linked. */
    serverUrl: string;
    onmanage: () => Promise<void>;
    /** The FUTO account's own page, in the browser. */
    onmanageaccount: () => Promise<void>;
    onchangevaultpassword: () => void;
    onnewrecoverykey: () => Promise<void>;
    /** Each asks first; settles once done or declined. */
    onrevokedevice: (sessionId: string) => Promise<void>;
    ondeleteaccount: () => Promise<void>;
    onsignout: () => Promise<void>;
  }

  let {
    account,
    billing,
    devices,
    busy,
    serverUrl,
    onmanage,
    onmanageaccount,
    onchangevaultpassword,
    onnewrecoverykey,
    onrevokedevice,
    ondeleteaccount,
    onsignout,
  }: Props = $props();

  /** What a disabled button says to a verb. */
  function unlessBusy(act: () => void | Promise<void>) {
    return () => (busy ? puppetRefusal(409, 'hosted sync is busy') : act());
  }

  /**
   * A subscription bought in an app store is managed in that store, which this
   * computer cannot open, so the card says where instead of offering a button.
   * A web one is managed in the web portal, as far as Rust's
   * `hosted_portal_surface` lets this build link to it (`billing.portal`);
   * where it may not, the card would name the website instead.
   */
  const managedInStore = $derived(billing?.source === 'appStore' || billing?.source === 'play');
  const portalLinked = $derived(!managedInStore && billing?.portal === 'linkOut');
  const websiteName = $derived(hostedWebsiteName(serverUrl));

  $effect(() =>
    registerPuppetVerbs(() => [
      ...(portalLinked
        ? [
            puppetVerb('ManageSubscription', {}, unlessBusy(onmanage), {
              controls: ['sync.hosted.account.manageSubscription'],
            }),
          ]
        : []),
      puppetVerb('ManageFutoAccount', {}, unlessBusy(onmanageaccount), {
        controls: ['sync.hosted.account.manageAccount'],
      }),
      puppetVerb('OpenVaultPasswordChange', {}, unlessBusy(onchangevaultpassword), {
        controls: ['sync.hosted.account.changeVaultPassword'],
      }),
      puppetVerb('ReplaceRecoveryKey', {}, unlessBusy(onnewrecoverykey), {
        controls: ['sync.hosted.account.newRecoveryKey'],
      }),
      puppetVerb(
        'RevokeDevice',
        { sessionId: 'string', ...ANSWER_PARAM },
        (args) => {
          const sessionId = args.sessionId as string;
          if (!devices?.some((device) => device.id === sessionId)) {
            return puppetRefusal(
              404,
              `no device ${sessionId}; signed in: ${(devices ?? []).map((device) => device.id).join(', ')}`,
            );
          }
          if (busy) return puppetRefusal(409, 'hosted sync is busy');
          return throughConfirmation(() => onrevokedevice(sessionId));
        },
        { controls: ['sync.hosted.devices.revoke.action'] },
      ),
      puppetVerb(
        'DeleteAccount',
        ANSWER_PARAM,
        () =>
          busy ? puppetRefusal(409, 'hosted sync is busy') : throughConfirmation(ondeleteaccount),
        { controls: ['sync.hosted.account.delete.button'] },
      ),
      puppetVerb('SignOutOfFuto', ANSWER_PARAM, () => throughConfirmation(onsignout), {
        controls: ['sync.hosted.account.signOut'],
      }),
    ]),
  );

  const state = $derived(billing ? resolveLocalizedMessage(subscriptionStateMessage(billing)) : '');
  const source = $derived(billing ? subscriptionSourceMessage(billing.source) : null);

  function lastUsed(device: DeviceSessionOutput): string {
    const when = Date.parse(device.lastUsedAt);
    return Number.isNaN(when) ? '' : localizedRelativeTime(when);
  }
</script>

<p class="hosted-title">{localizedText('sync.hosted.account.heading')}</p>

<p class="hosted-account-email">{account?.email ?? ''}</p>
<div class="hosted-account-facts">
  {#if account?.region}
    <!-- The region's name is the server's, rendered as it gives it. -->
    <p>{localizedText('sync.hosted.account.region', { region: account.region.name })}</p>
  {/if}
  {#if account}
    <p>
      {localizedText('sync.hosted.account.usage', {
        size: localizedFileSize(account.usage.storedBytes),
      })}
    </p>
  {/if}
  <p class="hosted-account-state">{state}</p>
  {#if source}
    <p>{resolveLocalizedMessage(source)}</p>
  {/if}
</div>

{#if managedInStore}
  <p class="settings-btn-desc settings-hint">
    {billing?.source === 'appStore'
      ? localizedText('sync.hosted.account.managedInAppStore')
      : localizedText('sync.hosted.account.managedInPlay')}
  </p>
{:else if billing && !portalLinked}
  <p class="settings-btn-desc settings-hint">
    {localizedText('sync.hosted.account.manageOnWebsite', { site: websiteName })}
  </p>
{:else}
  <div class="settings-actions">
    <button
      class="settings-btn settings-btn-inline"
      onclick={() => void onmanage()}
      disabled={busy}
    >
      {localizedText('sync.hosted.account.manageSubscription')}
    </button>
  </div>
{/if}

<div class="settings-actions">
  <button
    class="settings-btn settings-btn-inline"
    onclick={() => void onmanageaccount()}
    disabled={busy}
  >
    {localizedText('sync.hosted.account.manageAccount')}
  </button>
</div>

<!-- Neither asks for a current secret: this device already holds the vault
     key, and a device set up by scanning a code never knew the vault password
     (ADR 0014, decision 11). -->
<div class="settings-actions">
  <button class="settings-btn settings-btn-inline" onclick={onchangevaultpassword} disabled={busy}>
    {localizedText('sync.hosted.account.changeVaultPassword')}
  </button>
  <button
    class="settings-btn settings-btn-inline"
    onclick={() => void onnewrecoverykey()}
    disabled={busy}
  >
    {localizedText('sync.hosted.account.newRecoveryKey')}
  </button>
</div>

<p class="hosted-subheading">{localizedText('sync.hosted.devices.title')}</p>
{#if devices}
  <ul class="hosted-devices">
    {#each devices as device (device.id)}
      <li class="hosted-device">
        <span class="hosted-device-name">
          <!-- What the device signed in as: its own name, or its browser's
               User-Agent when it gave none. Rendered as given. -->
          {device.deviceName ?? device.userAgent}
          <span class="hosted-device-detail">
            {device.current
              ? localizedText('sync.hosted.devices.thisDevice')
              : localizedText('sync.hosted.devices.lastUsed', { when: lastUsed(device) })}
          </span>
        </span>
        <button
          class="settings-link-btn"
          onclick={() => void onrevokedevice(device.id)}
          disabled={busy}
        >
          {localizedText('sync.hosted.devices.revoke.action')}
        </button>
      </li>
    {/each}
  </ul>
{/if}

<button class="settings-link-btn" onclick={() => void onsignout()}>
  {localizedText('sync.hosted.account.signOut')}
</button>

<p class="hosted-subheading">{localizedText('sync.hosted.account.delete.heading')}</p>
<p class="settings-btn-desc settings-hint">{localizedText('sync.hosted.account.delete.body')}</p>
<div class="settings-actions">
  <button
    class="settings-btn settings-btn-inline"
    onclick={() => void ondeleteaccount()}
    disabled={busy}
  >
    {localizedText('sync.hosted.account.delete.button')}
  </button>
</div>
