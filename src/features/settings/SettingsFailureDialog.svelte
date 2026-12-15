<script lang="ts">
  import { puppetVerb } from '$app/puppet/puppetRegistry';
  import Modal from '$shared/dialogs/Modal.svelte';
  import { localizedText } from '$shared/localization';

  interface Props {
    title: string;
    /** Paragraphs under the title: what happened, and what to do about it. */
    details: string[];
    onclose: () => void;
  }

  let { title, details, onclose }: Props = $props();

  const verbs = () => [
    puppetVerb('CloseFailureDialog', {}, onclose, { controls: ['common.actions.close'] }),
  ];
</script>

<Modal {title} ondismiss={onclose} {verbs}>
  {#each details as detail (detail)}
    <p class="confirm-dialog-message settings-failure-detail">{detail}</p>
  {/each}
  <div class="modal-actions">
    <button class="modal-btn modal-btn-primary" onclick={onclose}>
      {localizedText('common.actions.close')}
    </button>
  </div>
</Modal>

<style>
  .settings-failure-detail + .settings-failure-detail {
    margin-top: 12px;
  }
</style>
