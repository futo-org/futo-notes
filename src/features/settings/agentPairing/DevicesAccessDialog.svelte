<script lang="ts">
  import { ANSWER_PARAM, throughConfirmation } from '$app/puppet/puppetConfirm';
  import { puppetRefusal, puppetVerb, type PuppetVerb } from '$app/puppet/puppetRegistry';
  import Modal from '$shared/dialogs/Modal.svelte';
  import { localizedRelativeTime, localizedText } from '$shared/localization';
  import type { AccessSessionOutput } from '$lib/platform/tauri';

  import { serverTime, sessionName, type AgentPairing } from './agentPairing.svelte';

  interface Props {
    pairing: AgentPairing;
  }

  let { pairing }: Props = $props();

  const devices = $derived(pairing.list?.sessions.filter((s) => s.kind === 'device') ?? []);
  const agents = $derived(pairing.list?.sessions.filter((s) => s.kind === 'agent') ?? []);
  const invites = $derived(pairing.list?.pairing ? pairing.list.invites : []);
  const agent = $derived(pairing.selectedAgent);

  /** A server time, relative to now; verbatim if it cannot be read. */
  function when(value: string): string {
    const time = serverTime(value);
    return time === null ? value : localizedRelativeTime(time);
  }

  /** Whole minutes an unused invite has left, rounded up, never below 1. */
  function minutesLeft(expiresAt: string): number {
    const time = serverTime(expiresAt);
    return time === null ? 1 : Math.max(1, Math.ceil((time - Date.now()) / 60_000));
  }

  function agentLine(session: AccessSessionOutput): string {
    const time = when(session.lastUsedAt);
    return session.access === 'read'
      ? localizedText('sync.access.agentRead', { time })
      : localizedText('sync.access.agentWrite', { time });
  }

  function verbs(): PuppetVerb[] {
    if (agent) {
      return [
        puppetVerb('BackToDevices', {}, () => pairing.backToDevices(), {
          controls: ['common.actions.back'],
        }),
        puppetVerb(
          'RemoveAgentAccess',
          ANSWER_PARAM,
          () => throughConfirmation(() => pairing.removeSelectedAgent()),
          { controls: ['sync.access.remove'] },
        ),
      ];
    }
    return [
      puppetVerb('CloseDevicesAndAccess', {}, () => pairing.closeDevices(), {
        controls: ['common.actions.done'],
      }),
      ...(pairing.listFailed
        ? [
            puppetVerb('RetryAccessList', {}, () => pairing.reloadList(), {
              controls: ['sync.access.retry'],
            }),
          ]
        : []),
      ...(devices.some((session) => session.removable)
        ? [
            puppetVerb(
              'RemoveDevice',
              { sessionId: 'string', ...ANSWER_PARAM },
              (args) => {
                const device = devices.find((session) => session.id === args.sessionId);
                if (!device?.removable) {
                  return puppetRefusal(
                    404,
                    `no removable device ${String(args.sessionId)}; removable: ${devices
                      .filter((session) => session.removable)
                      .map((session) => session.id)
                      .join(', ')}`,
                  );
                }
                return throughConfirmation(() => pairing.removeDevice(device.id));
              },
              {
                controls: ['sync.hosted.devices.revoke.action'],
                controlsMatching: '[data-device-session-id]',
              },
            ),
          ]
        : []),
      ...(agents.length > 0
        ? [
            puppetVerb(
              'OpenAgent',
              { name: 'string?', sessionId: 'string?' },
              (args) => {
                // By the name its row shows, or by id when two agents share a name.
                const matches = agents.filter((session) =>
                  typeof args.sessionId === 'string'
                    ? session.id === args.sessionId
                    : sessionName(session) === args.name,
                );
                if (matches.length !== 1) {
                  const listed = agents.map((s) => `${JSON.stringify(sessionName(s))} (${s.id})`);
                  return puppetRefusal(
                    matches.length === 0 ? 404 : 409,
                    `${matches.length === 0 ? 'no such agent' : 'name or id it'}; agents: ${listed.join(', ')}`,
                  );
                }
                pairing.openAgent(matches[0].id);
                return undefined;
              },
              { controlsMatching: '[data-agent-session-id]' },
            ),
          ]
        : []),
      ...(invites.length > 0
        ? [
            puppetVerb(
              'CancelUnusedInvite',
              { index: 'integer?', inviteId: 'string?' },
              (args) => {
                // By its place in the list (0 is the newest), or by id.
                const invite =
                  typeof args.inviteId === 'string'
                    ? invites.find((candidate) => candidate.id === args.inviteId)
                    : invites[typeof args.index === 'number' ? args.index : 0];
                if (!invite) {
                  return puppetRefusal(
                    404,
                    `no such unused invite; ${invites.length} listed: ${invites.map((i) => i.id).join(', ')}`,
                  );
                }
                return pairing.cancelListedInvite(invite.id);
              },
              { controls: ['common.actions.cancel'], controlsMatching: '[data-invite-id]' },
            ),
          ]
        : []),
    ];
  }
</script>

<Modal
  title={agent ? sessionName(agent) : localizedText('sync.access.title')}
  cardClass="pairing-dialog"
  ondismiss={() => pairing.closeDevices()}
  {verbs}
>
  {#if agent}
    <button class="pairing-link pairing-back" onclick={() => pairing.backToDevices()}>
      {localizedText('common.actions.back')}
    </button>
    <div class="pairing-facts">
      <div class="pairing-fact">
        <span class="pairing-fact-label">{localizedText('sync.pairing.accessLabel')}</span>
        <span>
          {agent.access === 'read'
            ? localizedText('sync.access.accessRead')
            : localizedText('sync.access.accessWrite')}
        </span>
      </div>
      <div class="pairing-fact">
        <span class="pairing-fact-label">{localizedText('sync.access.connectedLabel')}</span>
        <span>{when(agent.createdAt)}</span>
      </div>
      {#if agent.ip}
        <div class="pairing-fact">
          <span class="pairing-fact-label">
            {localizedText('sync.access.fromLabel')}
            <span class="pairing-tag">{localizedText('sync.pairing.serverSaw')}</span>
          </span>
          <span data-testid="agent-ip">{agent.ip}</span>
        </div>
      {/if}
      <div class="pairing-fact">
        <span class="pairing-fact-label">{localizedText('sync.access.lastUsedLabel')}</span>
        <span>{when(agent.lastUsedAt)}</span>
      </div>
    </div>
    {#if pairing.devicesErrorText}
      <p class="modal-error" role="alert">{pairing.devicesErrorText}</p>
    {/if}
    <div class="modal-actions">
      <button
        class="modal-btn modal-btn-warning pairing-danger-fill"
        onclick={() => void pairing.removeSelectedAgent()}
      >
        {localizedText('sync.access.remove')}
      </button>
    </div>
  {:else}
    {#if pairing.devicesErrorText}
      <p class="modal-error" role="alert">{pairing.devicesErrorText}</p>
    {/if}
    {#if pairing.listFailed}
      <p class="modal-error" role="alert">{localizedText('sync.access.loadFailed')}</p>
      <button class="pairing-link" onclick={() => void pairing.reloadList()}>
        {localizedText('sync.access.retry')}
      </button>
    {:else if pairing.list}
      <p class="pairing-heading">{localizedText('sync.access.devicesHeading')}</p>
      <ul class="pairing-list" data-testid="devices-list">
        {#each devices as device (device.id)}
          <li class="pairing-list-row">
            <span class="pairing-option-text">
              <span class="pairing-option-label">{sessionName(device)}</span>
              <span class="pairing-option-detail">
                {device.current
                  ? localizedText('sync.access.thisDevice')
                  : localizedText('sync.access.lastUsed', { time: when(device.lastUsedAt) })}
              </span>
            </span>
            {#if device.removable}
              <button
                class="pairing-link pairing-danger"
                data-device-session-id={device.id}
                onclick={() => void pairing.removeDevice(device.id)}
              >
                {localizedText('sync.hosted.devices.revoke.action')}
              </button>
            {/if}
          </li>
        {/each}
      </ul>

      <p class="pairing-heading">{localizedText('sync.access.agentsHeading')}</p>
      {#if agents.length === 0}
        <p class="pairing-fine-print pairing-left">{localizedText('sync.access.noAgents')}</p>
      {:else}
        <ul class="pairing-list" data-testid="agents-list">
          {#each agents as session (session.id)}
            <li>
              <button
                class="pairing-list-row pairing-list-button"
                data-agent-session-id={session.id}
                onclick={() => pairing.openAgent(session.id)}
              >
                <span class="pairing-option-text">
                  <span class="pairing-option-label">{sessionName(session)}</span>
                  <span class="pairing-option-detail">{agentLine(session)}</span>
                </span>
                <span class="pairing-row-chevron" aria-hidden="true">›</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if invites.length > 0}
        <p class="pairing-heading">{localizedText('sync.access.invitesHeading')}</p>
        <ul class="pairing-list" data-testid="invites-list">
          {#each invites as invite (invite.id)}
            <li class="pairing-list-row">
              <span class="pairing-option-text">
                <span class="pairing-option-label">
                  {invite.access === 'read'
                    ? localizedText('sync.access.inviteRead')
                    : localizedText('sync.access.inviteWrite')}
                </span>
                <span class="pairing-option-detail">
                  {localizedText('sync.access.inviteExpires', {
                    minutes: minutesLeft(invite.expiresAt),
                  })}
                </span>
              </span>
              <button
                class="pairing-link pairing-danger"
                data-invite-id={invite.id}
                onclick={() => void pairing.cancelListedInvite(invite.id)}
              >
                {localizedText('common.actions.cancel')}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    <div class="modal-actions">
      <button class="modal-btn modal-btn-primary" onclick={() => pairing.closeDevices()}>
        {localizedText('common.actions.done')}
      </button>
    </div>
  {/if}
</Modal>
