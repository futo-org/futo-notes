<script lang="ts">
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import type { RegionOutput } from '$features/sync/syncContract.generated';
  import { localizedText } from '$shared/localization';

  interface Props {
    /** The deployment's regions, in its own order. Names are the server's. */
    regions: RegionOutput[];
    busy: boolean;
    onchoose: (regionId: string) => Promise<void>;
  }

  let { regions, busy, onchoose }: Props = $props();

  // Nothing is pre-selected: the choice is permanent, so it is made, not accepted.
  let selected = $state<string | null>(null);

  $effect(() =>
    registerPuppetVerbs(() => [
      puppetVerb(
        'ChooseRegion',
        { regionId: 'string' },
        (args) => {
          const regionId = args.regionId as string;
          if (!regions.some((region) => region.id === regionId)) {
            return puppetRefusal(
              404,
              `no region ${regionId}; this server offers ${regions.map((region) => region.id).join(', ')}`,
            );
          }
          if (busy) return puppetRefusal(409, 'hosted sync is busy');
          selected = regionId;
          return onchoose(regionId);
        },
        { controls: ['sync.hosted.region.button'] },
      ),
    ]),
  );
</script>

<p class="hosted-title">{localizedText('sync.hosted.region.title')}</p>
<p class="hosted-body">{localizedText('sync.hosted.region.body')}</p>
<p class="hosted-warning" role="note">{localizedText('sync.hosted.region.permanent')}</p>

<div
  class="hosted-regions"
  role="radiogroup"
  aria-label={localizedText('sync.hosted.region.listAccessibilityLabel')}
>
  {#each regions as region (region.id)}
    <label class="hosted-region">
      <input
        type="radio"
        name="hosted-region"
        value={region.id}
        bind:group={selected}
        disabled={busy}
      />
      <span class="hosted-region-name">{region.name}</span>
      <span class="hosted-region-description">{region.description}</span>
    </label>
  {/each}
</div>

<div class="settings-actions">
  <button
    class="settings-btn settings-btn-inline"
    onclick={() => selected && void onchoose(selected)}
    disabled={busy || selected === null}
  >
    {localizedText('sync.hosted.region.button')}
  </button>
</div>
