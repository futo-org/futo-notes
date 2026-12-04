<script lang="ts">
  import { Image } from '@lucide/svelte';
  import {
    devCrashlogBaseUrl,
    setUsingStagingCrashlog,
    usingStagingCrashlog,
  } from '$features/system/crashlogEndpoint';

  import { createFeedbackForm } from './createFeedbackForm.svelte';
  import { localizedText } from '$shared/localization';
  import './feedback.css';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';

  interface Props {
    onsent: () => void;
  }

  let { onsent }: Props = $props();

  const form = createFeedbackForm(() => onsent());

  let useStaging = $state(usingStagingCrashlog());

  $effect(() => () => form.dispose());

  $effect(() =>
    registerPuppetVerbs(() => [
      puppetVerb(
        'SetFeedbackMessage',
        { message: 'string' },
        (args) => form.setMessage(args.message as string),
        { controls: ['feedback.placeholder'] },
      ),
      puppetVerb(
        'SetFeedbackEmail',
        { email: 'string' },
        (args) => form.setEmail(args.email as string),
        { controls: ['feedback.emailPlaceholder'] },
      ),
      // The file dialog is the OS's; the verb names the file instead.
      puppetVerb(
        'AttachImage',
        { path: 'string' },
        (args) => {
          if (!form.canAttach) return puppetRefusal(409, 'attachment limit reached');
          return form.attachImages([args.path as string]);
        },
        { controls: ['feedback.addScreenshot'] },
      ),
      puppetVerb('RemoveFeedbackAttachment', { index: 'integer' }, (args) => {
        const index = args.index as number;
        if (!form.attachments[index]) {
          return puppetRefusal(400, `there are ${form.attachments.length} attachments`);
        }
        form.removeAttachment(index);
        return undefined;
      }),
      puppetVerb(
        'SendFeedback',
        {},
        () => {
          if (!form.canSend) return puppetRefusal(409, 'nothing to send, or already sending');
          return form.send();
        },
        { controls: ['common.actions.send'] },
      ),
      puppetVerb(
        'SetStagingCrashlog',
        { enabled: 'boolean' },
        (args) => {
          useStaging = args.enabled as boolean;
          setUsingStagingCrashlog(useStaging);
        },
        { controls: ['feedback.stagingServer'] },
      ),
    ]),
  );
</script>

<div class="feedback-form">
  <div>
    <label class="settings-input-label" for="feedback-message">
      {localizedText('feedback.messageLabel')}
    </label>
    <div class="feedback-message-wrap">
      <textarea
        id="feedback-message"
        class="settings-input feedback-message"
        rows="6"
        placeholder={localizedText('feedback.placeholder')}
        value={form.message}
        oninput={(event) => {
          form.setMessage(event.currentTarget.value);
          event.currentTarget.value = form.message;
        }}></textarea>
      <button
        class="feedback-attach"
        aria-label={localizedText('feedback.addScreenshot')}
        title={localizedText('feedback.addScreenshot')}
        disabled={!form.canAttach}
        onclick={() => void form.attachImages()}
      >
        <Image size={18} />
      </button>
    </div>
  </div>

  {#if form.attachments.length > 0}
    <div class="feedback-attachments">
      {#each form.attachments as attachment, index}
        <div class="feedback-attachment">
          <img
            src={attachment.previewUrl}
            alt={localizedText('feedback.attachedScreenshot', { index: index + 1 })}
          />
          <button
            class="feedback-attachment-remove"
            aria-label={localizedText('feedback.removeScreenshot', { index: index + 1 })}
            onclick={() => form.removeAttachment(index)}
          >
            ×
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <div>
    <label class="settings-input-label" for="feedback-email">
      {localizedText('feedback.emailLabel')}
    </label>
    <input
      id="feedback-email"
      class="settings-input feedback-email"
      type="email"
      autocomplete="email"
      spellcheck="false"
      placeholder={localizedText('feedback.emailPlaceholder')}
      value={form.email}
      oninput={(event) => form.setEmail(event.currentTarget.value)}
    />
  </div>

  {#if form.error}
    <p class="settings-warning">{form.error}</p>
  {/if}

  <div class="settings-actions feedback-actions">
    <button
      class="settings-btn settings-btn-inline feedback-send"
      disabled={!form.canSend}
      onclick={() => void form.send()}
    >
      {form.sending ? localizedText('feedback.sending') : localizedText('common.actions.send')}
    </button>
  </div>

  {#if import.meta.env.DEV}
    <label class="feedback-dev-endpoint">
      <input
        type="checkbox"
        bind:checked={useStaging}
        onchange={() => setUsingStagingCrashlog(useStaging)}
      />
      {localizedText('feedback.stagingServer')} — {devCrashlogBaseUrl(useStaging)}
    </label>
  {/if}
</div>
