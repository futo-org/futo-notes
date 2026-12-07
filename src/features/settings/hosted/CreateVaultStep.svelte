<script lang="ts">
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedText } from '$shared/localization';

  interface Props {
    busy: boolean;
    /** Creates the vault; the recovery-key save screen follows. */
    oncreate: () => Promise<void>;
  }

  let { busy, oncreate }: Props = $props();

  $effect(() =>
    registerPuppetVerbs(() => [
      puppetVerb(
        'CreateVault',
        {},
        () => (busy ? puppetRefusal(409, 'hosted sync is busy') : oncreate()),
        { controls: ['sync.hosted.createVault.button', 'sync.working'] },
      ),
    ]),
  );
</script>

<p class="hosted-title">{localizedText('sync.hosted.createVault.title')}</p>
<p class="hosted-body">{localizedText('sync.hosted.createVault.body')}</p>

<div class="settings-actions">
  <button class="settings-btn settings-btn-inline" onclick={() => void oncreate()} disabled={busy}>
    {busy ? localizedText('sync.working') : localizedText('sync.hosted.createVault.button')}
  </button>
</div>
