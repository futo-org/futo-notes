<script lang="ts">
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedAbsoluteDate, localizedText } from '$shared/localization';

  interface Props {
    email: string;
    /** RFC 3339: when the purge may begin. */
    purgeAt: string | null;
    busy: boolean;
    onrestore: () => Promise<void>;
  }

  let { email, purgeAt, busy, onrestore }: Props = $props();

  $effect(() =>
    registerPuppetVerbs(() => [
      puppetVerb(
        'RestoreAccount',
        {},
        () => (busy ? puppetRefusal(409, 'hosted sync is busy') : onrestore()),
        { controls: ['sync.hosted.pendingDeletion.restore'] },
      ),
    ]),
  );

  const purgeDate = $derived.by(() => {
    const when = purgeAt ? Date.parse(purgeAt) : Number.NaN;
    return Number.isNaN(when) ? null : localizedAbsoluteDate(when);
  });
</script>

<div class="hosted-banner" role="alert">
  <p class="hosted-banner-title">{localizedText('sync.hosted.pendingDeletion.title')}</p>
  <p class="hosted-banner-body">
    {purgeDate
      ? localizedText('sync.hosted.pendingDeletion.body', { date: purgeDate })
      : localizedText('sync.hosted.pendingDeletion.bodyNoDate')}
  </p>
  <div class="settings-actions">
    <button
      class="settings-btn settings-btn-inline"
      onclick={() => void onrestore()}
      disabled={busy}
    >
      {localizedText('sync.hosted.pendingDeletion.restore')}
    </button>
  </div>
</div>

<p class="hosted-account-email">{email}</p>
