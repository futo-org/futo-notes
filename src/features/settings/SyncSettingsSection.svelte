<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedRelativeTime, localizedText } from '$shared/localization';

  import ServerAccessGroups from './agentPairing/ServerAccessGroups.svelte';
  import type { SyncSettings } from './createSyncSettings.svelte';

  interface Props {
    sync: SyncSettings;
    backgroundError: boolean;
    backgroundErrorMessage: string;
    reconnecting: boolean;
  }

  let { sync, backgroundError, backgroundErrorMessage, reconnecting }: Props = $props();

  // Each verb exists while the markup below draws its controls.
  $effect(() =>
    registerPuppetVerbs(() =>
      !sync.connected
        ? [
            puppetVerb(
              'ConnectSync',
              { url: 'string?', password: 'string?' },
              (args) => {
                if (sync.busy) return puppetRefusal(409, 'sync is busy');
                if (typeof args.url === 'string') sync.url = args.url;
                if (typeof args.password === 'string') sync.password = args.password;
                return sync.connect();
              },
              { controls: ['sync.connect', 'sync.serverUrl', 'sync.serverPasswordPlaceholder'] },
            ),
          ]
        : [
            puppetVerb(
              'SyncNow',
              sync.passwordSaved ? {} : { password: 'string?' },
              (args) => {
                if (sync.busy) return puppetRefusal(409, 'sync is busy');
                if (typeof args.password === 'string') sync.password = args.password;
                return sync.syncNow();
              },
              { controls: ['sync.syncNow', 'sync.restartPasswordPlaceholder'] },
            ),
            ...(sync.passwordSaved
              ? [
                  puppetVerb(
                    'ForgetSyncPassword',
                    ANSWER_PARAM,
                    () => throughConfirmation(sync.forgetPassword),
                    { controls: ['sync.forgetPassword'] },
                  ),
                ]
              : []),
            puppetVerb(
              'ResetSyncConnection',
              ANSWER_PARAM,
              () => throughConfirmation(sync.resetConnection),
              { controls: ['sync.resetConnection'] },
            ),
          ],
    ),
  );
</script>

<section class="settings-section">
  <h3 class="settings-section-title">{localizedText('settings.sections.sync')}</h3>
  <div class="settings-card">
    <label class="settings-input-label" for="sync-url">{localizedText('sync.serverUrl')}</label>
    <input
      id="sync-url"
      class="settings-input"
      class:settings-input-readonly={sync.connected}
      type="text"
      bind:value={sync.url}
      onclick={sync.handleUrlClick}
      readonly={sync.connected}
      placeholder="notes.example.com"
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
    />

    {#if !sync.connected}
      <label class="settings-input-label" for="sync-password">
        {localizedText('sync.password')}
      </label>
      <input
        id="sync-password"
        class="settings-input"
        type="password"
        bind:value={sync.password}
        placeholder={localizedText('sync.serverPasswordPlaceholder')}
        autocapitalize="off"
        autocomplete="current-password"
        spellcheck="false"
      />
      <p class="settings-btn-desc settings-hint">
        {localizedText('sync.passwordHelp')}
      </p>
      <div class="settings-actions">
        <button
          class="settings-btn settings-btn-inline"
          onclick={sync.connect}
          disabled={sync.busy}
        >
          {sync.busy ? localizedText('sync.working') : localizedText('sync.connect')}
        </button>
      </div>
    {:else}
      {#if !sync.passwordSaved}
        <label class="settings-input-label" for="sync-password">
          {localizedText('sync.vaultPassword')}
        </label>
        <input
          id="sync-password"
          class="settings-input"
          type="password"
          bind:value={sync.password}
          placeholder={localizedText('sync.restartPasswordPlaceholder')}
          autocapitalize="off"
          autocomplete="current-password"
          spellcheck="false"
        />
      {:else}
        <p class="settings-btn-desc settings-hint">{localizedText('sync.passwordSavedOnDevice')}</p>
      {/if}
      <div class="settings-actions">
        <button
          class="settings-btn settings-btn-inline"
          onclick={sync.syncNow}
          disabled={sync.busy}
        >
          {sync.busy ? localizedText('sync.working') : localizedText('sync.syncNow')}
        </button>
      </div>
      {#if sync.passwordSaved}
        <button class="settings-link-btn" onclick={() => void sync.forgetPassword()}>
          {localizedText('sync.forgetPassword')}
        </button>
      {/if}
      <button class="settings-link-btn" onclick={() => void sync.resetConnection()}>
        {localizedText('sync.resetConnection')}
      </button>
    {/if}

    <p class="settings-btn-desc settings-hint">
      {localizedText('sync.lastSyncValue', {
        time: sync.lastSyncedAt
          ? localizedRelativeTime(sync.lastSyncedAt)
          : localizedText('sync.never'),
      })}
    </p>
    {#if sync.status}
      <p class="settings-btn-desc settings-hint">{sync.status}</p>
    {:else if backgroundError}
      <p class="settings-btn-desc settings-hint">{backgroundErrorMessage}</p>
    {:else if reconnecting}
      <p class="settings-btn-desc settings-hint">{localizedText('sync.status.reconnecting')}</p>
    {/if}
    {#if sync.secretsInFile}
      <p class="settings-btn-desc settings-hint">{localizedText('sync.secretsInFile')}</p>
    {/if}
  </div>
</section>

<!-- Your server and Access: only while connected to a self-hosted server, which is the only
     server this section connects to. -->
{#if sync.connected}
  {#key sync.url}
    <ServerAccessGroups serverUrl={sync.url} />
  {/key}
{/if}
