<script lang="ts">
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedText } from '$shared/localization';

  import { AgentPairing, type HostedPairing } from './agentPairing.svelte';
  import DevicesAccessDialog from './DevicesAccessDialog.svelte';
  import PairAgentDialog from './PairAgentDialog.svelte';
  import './agentPairing.css';

  interface Props {
    /** The server this vault is connected to. */
    serverUrl: string;
    /** Set on the hosted account screen, where a row is removed by the hosted revoke. */
    hosted?: HostedPairing;
  }

  let { serverUrl, hosted }: Props = $props();

  // One per mount: the groups only exist while connected, so a new connection is a new screen.
  // svelte-ignore state_referenced_locally
  const pairing = new AgentPairing(serverUrl, hosted ?? null);
  void pairing.load();
  $effect(() => () => pairing.dispose());

  // Hosted: pairing is offered until the access list says the server predates it.
  const canPair = $derived(
    hosted ? pairing.pairingSupported : pairing.infoLoaded && pairing.pairingSupported,
  );

  $effect(() =>
    registerPuppetVerbs(() => [
      ...(hosted
        ? []
        : [
            puppetVerb(
              'OpenServerUpdateInstructions',
              {},
              () => {
                if (!pairing.links) return puppetRefusal(503, 'the update link has not loaded yet');
                pairing.openUpdateInstructions();
                return undefined;
              },
              { controls: ['sync.serverInfo.updateLink'] },
            ),
          ]),
      puppetVerb(
        'OpenPairing',
        {},
        () => {
          if (!hosted && !pairing.infoLoaded) {
            return puppetRefusal(503, 'the server has not answered yet');
          }
          if (!canPair) return puppetRefusal(409, 'this server needs updating before it can pair');
          pairing.openPair();
          return undefined;
        },
        { controls: ['sync.pairing.open'] },
      ),
      puppetVerb(
        'OpenDevicesAndAccess',
        {},
        () => {
          if (!hosted && !canPair) {
            return puppetRefusal(409, 'this server needs updating before it can pair');
          }
          pairing.openDevices();
          return undefined;
        },
        { controls: ['sync.access.title'] },
      ),
    ]),
  );
</script>

{#if !hosted}
  <section class="settings-section" data-testid="server-info-group">
    <h3 class="settings-section-title">{localizedText('sync.serverInfo.heading')}</h3>
    <div class="settings-card pairing-card-rows">
      <div class="pairing-row">
        <span class="pairing-row-label">{localizedText('sync.serverInfo.version')}</span>
        <span class="pairing-row-value" data-testid="server-version">{pairing.versionText}</span>
      </div>
      <button
        class="pairing-row pairing-row-button pairing-row-accent"
        onclick={() => pairing.openUpdateInstructions()}
        disabled={!pairing.links}
      >
        <span class="pairing-external">{localizedText('sync.serverInfo.updateLink')}</span>
      </button>
    </div>
  </section>
{/if}

<section class="settings-section" data-testid="access-group">
  <h3 class="settings-section-title">{localizedText('sync.pairing.sectionHeading')}</h3>
  <div class="settings-card pairing-card-rows">
    {#if !hosted || canPair}
      <button
        class="pairing-row pairing-row-button pairing-row-accent"
        onclick={() => pairing.openPair()}
        disabled={!canPair}
      >
        <span>{localizedText('sync.pairing.open')}</span>
        <span class="pairing-row-chevron" aria-hidden="true">›</span>
      </button>
    {/if}
    {#if pairing.tooOld}
      <div class="pairing-notice" role="status">
        <p>{localizedText('sync.serverInfo.tooOldForPairing')}</p>
        <button
          class="pairing-link pairing-external"
          onclick={() => pairing.openUpdateInstructions()}
        >
          {localizedText('sync.serverInfo.updateLink')}
        </button>
      </div>
    {:else}
      <button
        class="pairing-row pairing-row-button"
        onclick={() => pairing.openDevices()}
        disabled={!hosted && !canPair}
      >
        <span>{localizedText('sync.access.title')}</span>
        <span class="pairing-row-value">
          {#if pairing.accessCount !== null}<span data-testid="access-count">
              {pairing.accessCount}
            </span>{/if}
          <span class="pairing-row-chevron" aria-hidden="true">›</span>
        </span>
      </button>
    {/if}
  </div>
</section>

{#if pairing.pairOpen}
  <PairAgentDialog {pairing} />
{/if}
{#if pairing.devicesOpen}
  <DevicesAccessDialog {pairing} />
{/if}
