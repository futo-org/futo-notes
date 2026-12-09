import { getFS } from '$lib/platform';
import { localizedText } from '$shared/localization';

import { ImageTooLargeError, normalizeFeedbackImage } from './normalizeImage';
import { submitFeedback } from './submitFeedback';

const DRAFT_KEY = 'futo_feedback_draft';
const EMAIL_KEY = 'futo_feedback_email';

function loadSaved(key: string): string {
  try {
    return window.localStorage.getItem(key) ?? '';
  } catch {
    return '';
  }
}

function saveOrClear(key: string, value: string): void {
  try {
    if (value.trim()) window.localStorage.setItem(key, value);
    else window.localStorage.removeItem(key);
  } catch {
    return;
  }
}

export const MAX_ATTACHMENTS = 3;
const MAX_MESSAGE_LENGTH = 10_000;

// The crashlog server's rule, copied in each shell (drift-registry
// `feedback-email-pattern`) so Send never meets a 400 for the address.
const EMAIL_PATTERN = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const MAX_EMAIL_LENGTH = 254;

const isValidEmail = (email: string) =>
  email.length <= MAX_EMAIL_LENGTH && EMAIL_PATTERN.test(email);

interface Attachment {
  bytes: ArrayBuffer;
  previewUrl: string;
}

export function createFeedbackForm(onsent: () => void) {
  let message = $state(loadSaved(DRAFT_KEY));
  let email = $state(loadSaved(EMAIL_KEY));
  let attachments = $state<Attachment[]>([]);
  let sending = $state(false);
  let error = $state('');

  const canSend = $derived(message.trim().length > 0 && !sending);

  function setMessage(value: string): void {
    message = value.slice(0, MAX_MESSAGE_LENGTH);
    saveOrClear(DRAFT_KEY, message);
  }

  function setEmail(value: string): void {
    email = value;
    error = '';
    saveOrClear(EMAIL_KEY, email);
  }

  function revokeAll(): void {
    for (const attachment of attachments) URL.revokeObjectURL(attachment.previewUrl);
  }

  async function attachImages(paths?: readonly string[]): Promise<void> {
    const fs = getFS();
    const remaining = MAX_ATTACHMENTS - attachments.length;
    if (remaining <= 0 || !fs.pickImages) return;
    error = '';
    try {
      const picked = await fs.pickImages({
        limit: remaining,
        filterName: localizedText('editor.images.filePickerFilter'),
        paths,
      });
      const added: Attachment[] = [];
      for (const image of picked) {
        const bytes = await normalizeFeedbackImage(image);
        added.push({ bytes, previewUrl: URL.createObjectURL(new Blob([bytes])) });
      }
      attachments = [...attachments, ...added];
    } catch (cause) {
      // No reason after it: the file plugin's and the image decoder's reasons are English text.
      error =
        cause instanceof ImageTooLargeError
          ? localizedText('feedback.screenshotsTooLarge')
          : localizedText('feedback.attachFailedTryAnother');
    }
  }

  function removeAttachment(index: number): void {
    const removed = attachments[index];
    if (removed) URL.revokeObjectURL(removed.previewUrl);
    attachments = attachments.filter((_, position) => position !== index);
  }

  async function send(): Promise<void> {
    if (!canSend) return;
    const replyTo = email.trim();
    if (replyTo && !isValidEmail(replyTo)) {
      error = localizedText('feedback.emailInvalid');
      return;
    }
    sending = true;
    error = '';
    try {
      await submitFeedback({
        message: message.trim(),
        email: replyTo || undefined,
        images: attachments.map((attachment) => attachment.bytes),
      });
      revokeAll();
      attachments = [];
      message = '';
      saveOrClear(DRAFT_KEY, '');
      onsent();
    } catch {
      // No reason after it: the browser's and the server's reasons are English text.
      error = localizedText('feedback.sendFailedRetry');
    } finally {
      sending = false;
    }
  }

  return {
    get message() {
      return message;
    },
    get email() {
      return email;
    },
    get attachments() {
      return attachments;
    },
    get sending() {
      return sending;
    },
    get error() {
      return error;
    },
    get canSend() {
      return canSend;
    },
    get canAttach() {
      return attachments.length < MAX_ATTACHMENTS;
    },
    setMessage,
    setEmail,
    attachImages,
    removeAttachment,
    send,
    dispose: revokeAll,
  };
}
