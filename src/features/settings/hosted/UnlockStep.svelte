<script lang="ts">
  import type { PairingState, UnlockDoor } from '../hostedSyncScreens';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedText } from '$shared/localization';

  import ScanDoor from './ScanDoor.svelte';

  interface Props {
    /** Which door is open. Owned by the caller so the choice survives a
        re-render of this step. */
    door: UnlockDoor;
    /** False for a vault set up by an earlier test build with no recovery
        key: only the scan door is offered, with a line saying why. */
    hasRecoveryKey: boolean;
    busy: boolean;
    /** What the scan door is doing, and what it has to draw. */
    pairing: PairingState;
    pairingPayload: string | null;
    pairingExpiresAt: string | null;
    ondoor: (door: UnlockDoor) => void;
    onrecoverykey: (typed: string) => Promise<void>;
    onshowpairingcode: () => Promise<void>;
    oncancelpairing: () => Promise<void>;
  }

  let {
    door,
    hasRecoveryKey,
    busy,
    pairing,
    pairingPayload,
    pairingExpiresAt,
    ondoor,
    onrecoverykey,
    onshowpairingcode,
    oncancelpairing,
  }: Props = $props();

  let typedRecoveryKey = $state('');

  // Both doors are one choice a person makes once (parent spec user story 19),
  // so they are both here from the start — unless the vault has no recovery key.
  const doors: UnlockDoor[] = $derived(hasRecoveryKey ? ['scan', 'recoveryKey'] : ['scan']);

  /** Unlock's click: nothing while the field is empty, as the button is then disabled. */
  function submit(): Promise<void> | undefined {
    if (busy || door !== 'recoveryKey' || !typedRecoveryKey) return undefined;
    return onrecoverykey(typedRecoveryKey);
  }

  // What the agent calls each door: `scan` is THIS device showing a code for another to
  // scan, which a name with "scan" in it would read backwards.
  const METHODS: Record<UnlockDoor, string> = {
    recoveryKey: 'recoveryKey',
    scan: 'anotherDevice',
  };
  const doorOf = (method: string) => doors.find((option) => METHODS[option] === method);

  // The open door's field is the Unlock button's one argument, typed in as a person would.
  $effect(() =>
    registerPuppetVerbs(() => [
      puppetVerb(
        'SelectUnlockMethod',
        { method: Object.values(METHODS).join('|') as `${string}|${string}` },
        (args) => {
          const chosen = doorOf(args.method as string);
          if (!chosen) return puppetRefusal(409, 'this vault has no recovery key to type');
          ondoor(chosen);
          return undefined;
        },
      ),
      ...(door === 'recoveryKey'
        ? [
            puppetVerb(
              'UnlockVault',
              { recoveryKey: 'string' },
              (args) => {
                if (busy) return puppetRefusal(409, 'hosted sync is busy');
                typedRecoveryKey = args.recoveryKey as string;
                return submit() ?? puppetRefusal(409, 'the field is empty, so Unlock is disabled');
              },
              {
                controls: [
                  'sync.hosted.unlock.recoveryKeyPlaceholder',
                  'sync.hosted.unlock.button',
                  'sync.working',
                ],
              },
            ),
          ]
        : []),
    ]),
  );
</script>

<p class="hosted-title">{localizedText('sync.hosted.unlock.title')}</p>
<p class="hosted-body">{localizedText('sync.hosted.unlock.body')}</p>

<div
  class="hosted-doors"
  role="radiogroup"
  aria-label={localizedText('sync.hosted.unlock.doorsAccessibilityLabel')}
>
  {#each doors as option (option)}
    <button
      class="hosted-door"
      class:active={door === option}
      role="radio"
      aria-checked={door === option}
      onclick={() => ondoor(option)}
    >
      {localizedText(`sync.hosted.unlock.doors.${option}`)}
    </button>
  {/each}
</div>

{#if door === 'scan'}
  {#if !hasRecoveryKey}
    <p class="settings-btn-desc settings-hint">
      {localizedText('sync.hosted.unlock.noRecoveryKey')}
    </p>
  {/if}
  <ScanDoor
    {pairing}
    payload={pairingPayload}
    expiresAt={pairingExpiresAt}
    {busy}
    onshow={onshowpairingcode}
    oncancel={oncancelpairing}
  />
{:else}
  <label class="settings-input-label" for="hosted-unlock-recovery-key">
    {localizedText('sync.hosted.unlock.recoveryKeyLabel')}
  </label>
  <input
    id="hosted-unlock-recovery-key"
    class="settings-input"
    type="text"
    bind:value={typedRecoveryKey}
    placeholder={localizedText('sync.hosted.unlock.recoveryKeyPlaceholder')}
    autocapitalize="off"
    autocomplete="off"
    spellcheck="false"
    onkeydown={(event) => event.key === 'Enter' && submit()}
  />
  <p class="settings-btn-desc settings-hint">
    {localizedText('sync.hosted.unlock.recoveryKeyHint')}
  </p>
  <div class="settings-actions">
    <button
      class="settings-btn settings-btn-inline"
      onclick={submit}
      disabled={busy || !typedRecoveryKey}
    >
      {busy ? localizedText('sync.working') : localizedText('sync.hosted.unlock.button')}
    </button>
  </div>
{/if}
