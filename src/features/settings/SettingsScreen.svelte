<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb } from '$app/puppet/puppetRegistry';
  import { getPlatformFS, isTauri } from '$lib/platform';
  import { vaultStatus } from '$lib/platform/tauri';
  import { applyThemePreference } from '$features/system/theme';
  import { getAppVersion } from '$features/system/crashHandler';
  import { updateChecker } from '$features/system/updateChecker.svelte';
  import { selfUpdateSupported, updaterSupported } from '$features/system/updater';
  import {
    chooseNotesDirectory,
    chooseNotesDirectoryVerb,
    resetNotesDirectory,
  } from '$features/storage/notesDirectory';
  import { hostedSyncEnabled } from '$features/sync/hostedSyncEnabled';
  import type { SyncSummary } from '$features/sync/syncServiceE2ee';
  import { confirmDialog } from '$shared/dialogs/confirmDialog';
  import Modal from '$shared/dialogs/Modal.svelte';
  import { showGlobalToast } from '$shared/notifications/toastBus.svelte';
  import { desktopLocalization, localizedText } from '$shared/localization';
  import {
    getCachedPreferences,
    saveSelectedLanguageTag,
    savePreferences,
    type AppPreferences,
  } from '$shared/state/appState';

  import AppearanceSettingsSection from './AppearanceSettingsSection.svelte';
  import BlockingSettingsOverlay from './BlockingSettingsOverlay.svelte';
  import SettingsFailureDialog from './SettingsFailureDialog.svelte';
  import DangerSettingsSection from './DangerSettingsSection.svelte';
  import DevSyncErrorSettingsSection from './DevSyncErrorSettingsSection.svelte';
  import HostedSyncSettingsSection from './HostedSyncSettingsSection.svelte';
  import LicenseSettingsSection from '$features/license/LicenseSettingsSection.svelte';
  import IssueReportingSettingsSection from './IssueReportingSettingsSection.svelte';
  import LanguageSettingsSection from './LanguageSettingsSection.svelte';
  import StorageSettingsSection from './StorageSettingsSection.svelte';
  import SyncSettingsSection from './SyncSettingsSection.svelte';
  import UpdatesSettingsSection from './UpdatesSettingsSection.svelte';
  import { createHostedSyncSettings } from './createHostedSyncSettings.svelte';
  import { createSyncSettings } from './createSyncSettings.svelte';
  import { fullResetFailureMessage, type FullResetFailureMessage } from './fullResetFailureMessage';
  import './settings.css';

  type FullResetState =
    { kind: 'idle' } | { kind: 'running' } | { kind: 'failed'; message: FullResetFailureMessage };

  interface Props {
    onclose: () => void;
    /** Which section to reveal on open. The ambient "Unlicensed" label opens
     *  Settings at the License row rather than at the top, and the status
     *  bar's "Sync paused" opens it at Sync, where the banner and Subscribe are. */
    initialSection?: 'license' | 'sync' | null;
    backgroundSyncError: boolean;
    backgroundSyncErrorMessage: string;
    syncReconnecting: boolean;
    onsimulatesync: (summary: SyncSummary, trigger?: 'manual') => void | Promise<void>;
    onreset: () => Promise<void>;
    /** Leaving Settings after a full reset failed: the shell reloads, as after one that finished. */
    onfailedresetdismiss: () => void;
  }

  let {
    onclose,
    initialSection = null,
    backgroundSyncError,
    backgroundSyncErrorMessage,
    syncReconnecting,
    onsimulatesync,
    onreset,
    onfailedresetdismiss,
  }: Props = $props();

  let preferences = $state<AppPreferences>(copyPreferences(getCachedPreferences()));
  let notesDirectoryPath = $state('');
  let notesDirectoryState = $state<'loading' | 'memory' | 'path' | 'error'>(
    isTauri ? 'loading' : 'memory',
  );
  let isCustomDirectory = $state(false);
  let vaultAvailable = $state(true);
  let accessRefused = $state(false);
  let fullReset = $state<FullResetState>({ kind: 'idle' });
  let updateSupported = $state(false);
  const sync = createSyncSettings();
  // Off is not a variant of this screen — it is `SyncSettingsSection` alone,
  // exactly as it shipped, so a release build before launch cannot regress a
  // self-hosted user (ADR 0003, decision 13).
  const hostedSync = hostedSyncEnabled() ? createHostedSyncSettings() : null;
  // On open, and again whenever a hosted step settles or starts waiting on the
  // browser: sign-in, sign-out and cancel change which secrets this device holds.
  $effect(() => {
    void hostedSync?.screen;
    void hostedSync?.busy;
    void hostedSync?.waiting;
    sync.refreshSecretStorage();
  });

  // Opening Settings *at* a section: the ambient license label and the status
  // bar's "Sync paused". Scrolled after mount, so the dialog still opens at its
  // top and the reveal reads as a scroll rather than a jump-cut.
  let licenseSection: HTMLDivElement | null = $state(null);
  let syncSection: HTMLDivElement | null = $state(null);

  $effect(() => {
    const section =
      initialSection === 'license'
        ? licenseSection
        : initialSection === 'sync'
          ? syncSection
          : null;
    section?.scrollIntoView({ block: 'center' });
  });

  const notesDirectory = $derived.by(() => {
    if (notesDirectoryState === 'loading') return localizedText('settings.storage.loading');
    if (notesDirectoryState === 'memory') return localizedText('settings.storage.memoryVault');
    if (notesDirectoryState === 'error') return localizedText('settings.storage.unableToRead');
    return notesDirectoryPath;
  });

  const updateLocked = $derived(
    updateChecker.phase === 'downloading' ||
      updateChecker.phase === 'installing' ||
      updateChecker.phase === 'restart',
  );

  // Registered by the Modal, beside its sections' verbs: nothing behind the dialog is on offer.
  const settingsVerbs = () => [
    puppetVerb(
      'CloseSettings',
      {},
      () => {
        if (!canClose()) {
          return puppetRefusal(
            409,
            'a reset, a sync connection or an unconfirmed recovery key is in progress',
          );
        }
        close();
        return undefined;
      },
      { controls: ['settings.closeAccessibilityLabel'] },
    ),
    puppetVerb(
      'SetNotesDirectory',
      { path: 'string', ...ANSWER_PARAM },
      async (args) => {
        if (!isTauri) return puppetRefusal(409, 'the web build has no notes directory');
        return chooseNotesDirectoryVerb(args);
      },
      { controls: ['settings.storage.changeDirectory'] },
    ),
    puppetVerb(
      'ResetNotesDirectory',
      ANSWER_PARAM,
      () => {
        if (!isTauri) return puppetRefusal(409, 'the web build has no notes directory');
        return throughConfirmation(resetNotesDirectory);
      },
      { controls: ['settings.storage.resetToDefault'] },
    ),
    puppetVerb('CopyAppVersion', {}, copyVersion),
  ];

  function copyPreferences(source: AppPreferences): AppPreferences {
    return {
      appearance: { ...source.appearance },
      language: { ...source.language },
      crashReporting: { ...source.crashReporting },
      updates: { ...source.updates },
      sync: { ...source.sync },
    };
  }

  // The recovery-key save screen has no way out but confirming the key is
  // saved, and Settings closing would be one. A failed reset reloads instead,
  // and Rust shows the key again.
  function canClose(): boolean {
    if (fullReset.kind === 'running' || sync.connecting) return false;
    return fullReset.kind === 'failed' || hostedSync?.screen !== 'recoveryKey';
  }

  function close(): void {
    if (!canClose()) return;
    if (fullReset.kind === 'failed') onfailedresetdismiss();
    else onclose();
  }

  async function persistPreferences(): Promise<void> {
    preferences.language.selectedLanguageTag = desktopLocalization.selectedLanguageTag;
    if (!(await savePreferences(copyPreferences(preferences)))) {
      showGlobalToast({ path: 'settings.saveFailed' });
    }
  }

  async function changeLanguage(selectedLanguageTag: string | null): Promise<void> {
    const acceptedLanguageTag = desktopLocalization.setSelectedLanguageTag(selectedLanguageTag);
    preferences.language.selectedLanguageTag = acceptedLanguageTag;
    if (!(await saveSelectedLanguageTag(acceptedLanguageTag))) {
      showGlobalToast({ path: 'settings.language.saveFailed' });
    }
  }

  async function copyVersion(): Promise<void> {
    try {
      await (await getPlatformFS()).writeClipboardText(getAppVersion());
      showGlobalToast({ path: 'settings.about.versionCopied' });
    } catch (error) {
      console.warn('Failed to copy version:', error);
    }
  }

  function changeTheme(theme: AppPreferences['appearance']['theme']): void {
    preferences.appearance.theme = theme;
    void applyThemePreference(theme);
    void persistPreferences();
  }

  function toggleCrashReporting(): void {
    preferences.crashReporting.enabled = !preferences.crashReporting.enabled;
    if (!preferences.crashReporting.enabled) preferences.crashReporting.alwaysSend = false;
    void persistPreferences();
  }

  function toggleAlwaysSend(): void {
    preferences.crashReporting.alwaysSend = !preferences.crashReporting.alwaysSend;
    void persistPreferences();
  }

  function toggleUpdates(): void {
    if (updateLocked) return;
    preferences.updates.enabled = !preferences.updates.enabled;
    void persistPreferences();
    if (preferences.updates.enabled) void updateChecker.start();
    else updateChecker.disable();
  }

  async function confirmFullReset(): Promise<void> {
    const confirmed = await confirmDialog(localizedText('settings.danger.confirmation'), {
      title: localizedText('settings.danger.fullReset'),
      kind: 'warning',
    });
    if (!confirmed) return;

    fullReset = { kind: 'running' };
    try {
      await onreset();
    } catch (cause) {
      console.error('Full reset failed', cause);
      fullReset = { kind: 'failed', message: fullResetFailureMessage(cause) };
    }
  }

  // Un-awaited: the sync screen paints its "checking" line immediately and
  // fills in once Rust has answered (M1).
  if (hostedSync) void hostedSync.load();

  if (isTauri) {
    // Read the vault's *location*, not the vault: `vaultStatus` answers for a
    // folder that has gone missing too, where reading the config would leave
    // "Reset to default" hidden precisely when the vault is broken — exactly
    // when the user needs it.
    void vaultStatus()
      .then((status) => {
        notesDirectoryPath = status.displayPath;
        notesDirectoryState = 'path';
        isCustomDirectory = status.isCustom;
        vaultAvailable = status.available;
        accessRefused = status.accessRefused;
      })
      .catch((error) => {
        notesDirectoryState = 'error';
        console.warn('Failed to read notes directory:', error);
      });
  }
  if (updaterSupported() && import.meta.env.DEV) {
    // Show the Updates section in desktop dev builds for manual testing, even
    // though the packaged updater reports unsupported there.
    updateSupported = true;
  } else {
    void selfUpdateSupported().then((supported) => {
      updateSupported = supported;
    });
  }
</script>

<Modal
  ondismiss={close}
  cardClass="settings-panel"
  labelledBy="settings-title"
  verbs={settingsVerbs}
>
  <div class="settings-scroll">
    <header class="settings-header">
      <h2 class="settings-title" id="settings-title">{localizedText('settings.heading')}</h2>
      <button
        class="settings-close"
        aria-label={localizedText('settings.closeAccessibilityLabel')}
        onclick={close}
        disabled={!canClose()}
      >
        ×
      </button>
    </header>

    <div class="settings-content">
      <div bind:this={licenseSection}>
        <LicenseSettingsSection />
      </div>
      <StorageSettingsSection
        {notesDirectory}
        {isCustomDirectory}
        {vaultAvailable}
        {accessRefused}
        onchange={() => void chooseNotesDirectory()}
        onreset={() => void resetNotesDirectory()}
      />
      <AppearanceSettingsSection preference={preferences.appearance.theme} onchange={changeTheme} />
      <LanguageSettingsSection
        selectedLanguageTag={desktopLocalization.selectedLanguageTag}
        languages={desktopLocalization.availableLanguages}
        onchange={(selectedLanguageTag) => void changeLanguage(selectedLanguageTag)}
      />
      <div bind:this={syncSection}>
        {#if hostedSync}
          <HostedSyncSettingsSection
            hosted={hostedSync}
            {sync}
            backgroundError={backgroundSyncError}
            backgroundErrorMessage={backgroundSyncErrorMessage}
            reconnecting={syncReconnecting}
          />
        {:else}
          <SyncSettingsSection
            {sync}
            backgroundError={backgroundSyncError}
            backgroundErrorMessage={backgroundSyncErrorMessage}
            reconnecting={syncReconnecting}
          />
        {/if}
      </div>
      <IssueReportingSettingsSection
        enabled={preferences.crashReporting.enabled}
        alwaysSend={preferences.crashReporting.alwaysSend}
        ontoggleenabled={toggleCrashReporting}
        ontogglealwayssend={toggleAlwaysSend}
      />
      {#if updateSupported}
        <UpdatesSettingsSection
          enabled={preferences.updates.enabled}
          locked={updateLocked}
          ontoggle={toggleUpdates}
        />
      {/if}
      {#if import.meta.env.DEV}
        <DevSyncErrorSettingsSection simulate={onsimulatesync} />
      {/if}
      <DangerSettingsSection resetting={fullReset.kind === 'running'} onreset={confirmFullReset} />
      <button type="button" class="settings-version" onclick={copyVersion}>
        {localizedText('settings.about.versionLine', { version: getAppVersion() })}
      </button>
    </div>
  </div>

  {#if sync.connecting && sync.connectError}
    <SettingsFailureDialog
      title={localizedText('settings.sections.sync')}
      details={[sync.connectError]}
      onclose={sync.cancelConnect}
    />
  {:else if sync.connecting}
    <BlockingSettingsOverlay phase={sync.connectPhase} />
  {:else if fullReset.kind === 'running'}
    <BlockingSettingsOverlay phase={localizedText('settings.danger.deleting')} />
  {/if}
  {#if fullReset.kind === 'failed'}
    <SettingsFailureDialog
      title={fullReset.message.title}
      details={fullReset.message.details}
      onclose={close}
    />
  {/if}
</Modal>
