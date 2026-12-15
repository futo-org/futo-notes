<script lang="ts">
  import { puppetModalScope } from '$app/puppet/puppetRegistry';

  interface Props {
    phase: string;
  }

  let { phase }: Props = $props();

  // Covers the settings panel, so Settings' own verbs are out of reach under it.
  puppetModalScope();
</script>

<div class="connect-sync-overlay">
  <div class="connect-sync-spinner"></div>
  <div class="connect-sync-phase">{phase}</div>
</div>
