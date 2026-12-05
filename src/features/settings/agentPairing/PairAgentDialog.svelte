<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb, type PuppetVerb } from '$app/puppet/puppetRegistry';
  import Modal from '$shared/dialogs/Modal.svelte';
  import { localizedRelativeTime, localizedText } from '$shared/localization';

  import { serverTime, sessionName, type AgentPairing } from './agentPairing.svelte';

  interface Props {
    pairing: AgentPairing;
  }

  let { pairing }: Props = $props();

  const title = $derived.by(() => {
    switch (pairing.pairPhase) {
      case 'invite':
        return localizedText('sync.pairing.readyTitle');
      case 'used':
        return localizedText('sync.pairing.usedTitle');
      case 'expired':
        return localizedText('sync.pairing.expiredScreenTitle');
      default:
        return localizedText('sync.pairing.title');
    }
  });

  const accessText = (access: string): string =>
    access === 'read'
      ? localizedText('sync.access.accessRead')
      : localizedText('sync.access.accessWrite');

  const connectedValue = $derived.by(() => {
    const session = pairing.connectedSession;
    if (!session) return '';
    const created = serverTime(session.createdAt);
    const time = created === null ? session.createdAt : localizedRelativeTime(created);
    return session.ip
      ? localizedText('sync.pairing.connectedValue', { time, ipAddress: session.ip })
      : time;
  });

  // What this screen offers, read each time `actions` asks: it follows the phase.
  function verbs(): PuppetVerb[] {
    switch (pairing.pairPhase) {
      case 'choose':
      case 'creating':
        return [
          puppetVerb(
            'ChooseInviteAccess',
            { access: 'read|write' },
            (args) => {
              if (pairing.pairPhase === 'creating') return puppetRefusal(409, 'creating invite');
              pairing.pairAccess = args.access === 'read' ? 'read' : 'write';
              return undefined;
            },
            { controls: ['sync.pairing.accessRead', 'sync.pairing.accessWrite'] },
          ),
          puppetVerb(
            'CreateInvite',
            {},
            () => {
              if (pairing.pairPhase === 'creating') return puppetRefusal(409, 'creating invite');
              return pairing.createInvite();
            },
            { controls: ['sync.pairing.createInvite', 'sync.pairing.creating'] },
          ),
        ];
      case 'invite':
        return [
          puppetVerb('CopyInvitePrompt', {}, () => pairing.copyPrompt(), {
            controls: ['sync.pairing.copyPrompt', 'sync.pairing.copied'],
          }),
          puppetVerb('CancelInvite', {}, () => pairing.cancelInvite(), {
            controls: ['sync.pairing.cancelInvite'],
          }),
        ];
      case 'used':
        return [
          puppetVerb('FinishPairing', {}, () => pairing.closePair(), {
            controls: ['common.actions.done'],
          }),
          ...(pairing.connectedSession
            ? [
                puppetVerb(
                  'RemovePairedAccess',
                  ANSWER_PARAM,
                  () => throughConfirmation(() => pairing.removeConnected()),
                  { controls: ['sync.access.remove'] },
                ),
              ]
            : []),
        ];
      case 'expired':
        return [
          puppetVerb('MakeNewInvite', {}, () => pairing.openPair(), {
            controls: ['sync.pairing.newInvite'],
          }),
        ];
    }
  }
</script>

<Modal {title} cardClass="pairing-dialog" ondismiss={() => pairing.closePair()} {verbs}>
  {#if pairing.pairPhase === 'choose' || pairing.pairPhase === 'creating'}
    <p class="pairing-body">{localizedText('sync.pairing.intro')}</p>
    <p class="pairing-heading">{localizedText('sync.pairing.accessHeading')}</p>
    <div class="pairing-options" role="radiogroup">
      {#each ['read', 'write'] as const as access (access)}
        <button
          class="pairing-option"
          class:selected={pairing.pairAccess === access}
          role="radio"
          aria-checked={pairing.pairAccess === access}
          data-access={access}
          disabled={pairing.pairPhase === 'creating'}
          onclick={() => (pairing.pairAccess = access)}
        >
          <span class="pairing-radio" aria-hidden="true"></span>
          <span class="pairing-option-text">
            <span class="pairing-option-label">
              {access === 'read'
                ? localizedText('sync.pairing.accessRead')
                : localizedText('sync.pairing.accessWrite')}
            </span>
            <span class="pairing-option-detail">
              {access === 'read'
                ? localizedText('sync.pairing.accessReadDetail')
                : localizedText('sync.pairing.accessWriteDetail')}
            </span>
          </span>
        </button>
      {/each}
    </div>
    {#if pairing.pairErrorText}
      <p class="modal-error" role="alert">{pairing.pairErrorText}</p>
    {/if}
    <div class="modal-actions">
      <button class="modal-btn modal-btn-secondary" onclick={() => pairing.closePair()}>
        {localizedText('common.actions.cancel')}
      </button>
      <button
        class="modal-btn modal-btn-primary"
        disabled={pairing.pairPhase === 'creating'}
        onclick={() => void pairing.createInvite()}
      >
        {pairing.pairPhase === 'creating'
          ? localizedText('sync.pairing.creating')
          : localizedText('sync.pairing.createInvite')}
      </button>
    </div>
    <p class="pairing-fine-print">
      {localizedText('sync.pairing.finePrint', {
        minutes: pairing.links?.inviteMinutes ?? 30,
      })}
    </p>
  {:else if pairing.pairPhase === 'invite' && pairing.invite}
    <p class="pairing-body">
      {localizedText('sync.pairing.pasteHint')}
      {accessText(pairing.invite.access)}
    </p>
    <pre class="pairing-prompt" data-testid="invite-prompt">{pairing.prompt}</pre>
    <div class="modal-actions pairing-actions-split">
      <button class="modal-btn modal-btn-secondary" onclick={() => void pairing.cancelInvite()}>
        {localizedText('sync.pairing.cancelInvite')}
      </button>
      <button class="modal-btn modal-btn-primary" onclick={() => void pairing.copyPrompt()}>
        {pairing.copied
          ? localizedText('sync.pairing.copied')
          : localizedText('sync.pairing.copyPrompt')}
      </button>
    </div>
    <p class="pairing-waiting" role="status">
      <span class="pairing-spinner" aria-hidden="true"></span>
      {localizedText('sync.pairing.waiting', { remaining: pairing.remaining })}
    </p>
    {#if pairing.pairErrorText}
      <p class="modal-error" role="alert">{pairing.pairErrorText}</p>
    {/if}
  {:else if pairing.pairPhase === 'used'}
    <div class="pairing-connected">
      <div class="pairing-check" aria-hidden="true">✓</div>
      <p class="pairing-connected-title">
        {localizedText('sync.pairing.connectedTitle', {
          deviceName: sessionName(pairing.connectedSession),
        })}
      </p>
      {#if pairing.connectedSession}
        <div class="pairing-facts">
          <div class="pairing-fact">
            <span class="pairing-fact-label">{localizedText('sync.pairing.accessLabel')}</span>
            <span>{accessText(pairing.connectedSession.access)}</span>
          </div>
          <div class="pairing-fact">
            <span class="pairing-fact-label">
              {localizedText('sync.pairing.connectedLabel')}
              {#if pairing.connectedSession.ip}
                <span class="pairing-tag">{localizedText('sync.pairing.serverSaw')}</span>
              {/if}
            </span>
            <span data-testid="connected-value">{connectedValue}</span>
          </div>
        </div>
        <p class="pairing-fine-print">{localizedText('sync.pairing.notExpected')}</p>
      {/if}
      {#if pairing.pairErrorText}
        <p class="modal-error" role="alert">{pairing.pairErrorText}</p>
      {/if}
      <button class="modal-btn modal-btn-primary pairing-wide" onclick={() => pairing.closePair()}>
        {localizedText('common.actions.done')}
      </button>
      {#if pairing.connectedSession}
        <button class="pairing-link pairing-danger" onclick={() => void pairing.removeConnected()}>
          {localizedText('sync.access.remove')}
        </button>
      {/if}
    </div>
  {:else if pairing.pairPhase === 'expired'}
    <p class="pairing-expired-title">{localizedText('sync.pairing.expiredTitle')}</p>
    <p class="pairing-body">{localizedText('sync.pairing.expiredBody')}</p>
    <div class="modal-actions">
      <button class="modal-btn modal-btn-secondary" onclick={() => pairing.closePair()}>
        {localizedText('common.actions.cancel')}
      </button>
      <button class="modal-btn modal-btn-primary" onclick={() => pairing.openPair()}>
        {localizedText('sync.pairing.newInvite')}
      </button>
    </div>
  {/if}
</Modal>
