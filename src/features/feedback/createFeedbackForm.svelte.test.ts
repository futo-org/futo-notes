// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PickedImage } from '$lib/platform/types';

const submitFeedback = vi.fn();
const pickImages = vi.fn();
vi.mock('$lib/platform', () => ({ getFS: () => ({ pickImages }) }));
vi.mock('./submitFeedback', () => ({
  submitFeedback: (...args: unknown[]) => submitFeedback(...args),
}));

const { createFeedbackForm, MAX_ATTACHMENTS } = await import('./createFeedbackForm.svelte');

const savedDraft = () => window.localStorage.getItem('futo_feedback_draft') ?? '';
const savedEmail = () => window.localStorage.getItem('futo_feedback_email') ?? '';

function pngOfSize(bytes: number): PickedImage {
  const data = new Uint8Array(bytes);
  data.set([0x89, 0x50, 0x4e, 0x47]);
  return { bytes: data.buffer, extension: 'png' };
}

describe('createFeedbackForm', () => {
  beforeEach(() => {
    window.localStorage.clear();
    submitFeedback.mockReset();
    pickImages.mockReset();
    submitFeedback.mockResolvedValue(undefined);
    globalThis.URL.createObjectURL = vi.fn(() => 'blob:preview');
    globalThis.URL.revokeObjectURL = vi.fn();
  });

  it('cannot send a whitespace-only message', () => {
    const form = createFeedbackForm(() => {});
    form.setMessage('   \n  ');
    expect(form.canSend).toBe(false);
  });

  it('sends the trimmed message, then clears the form and the saved draft', async () => {
    const onsent = vi.fn();
    const form = createFeedbackForm(onsent);
    form.setMessage('  please add tables  ');
    await form.send();

    expect(submitFeedback).toHaveBeenCalledWith({
      message: 'please add tables',
      images: [],
    });
    expect(onsent).toHaveBeenCalled();
    expect(form.message).toBe('');
    expect(savedDraft()).toBe('');
  });

  it('sends the trimmed email and keeps it for the next feedback', async () => {
    const form = createFeedbackForm(() => {});
    form.setMessage('reply please');
    form.setEmail(' sam@example.com ');
    await form.send();

    expect(submitFeedback).toHaveBeenCalledWith(
      expect.objectContaining({ email: 'sam@example.com' }),
    );
    expect(form.email).toBe(' sam@example.com ');
    expect(createFeedbackForm(() => {}).email).toBe(' sam@example.com ');
  });

  it('sends no email when the field is blank', async () => {
    const form = createFeedbackForm(() => {});
    form.setMessage('anonymous');
    form.setEmail('   ');
    await form.send();

    expect(submitFeedback.mock.calls[0][0].email).toBeUndefined();
    expect(savedEmail()).toBe('');
  });

  it('refuses a malformed email without sending or losing anything', async () => {
    const onsent = vi.fn();
    const form = createFeedbackForm(onsent);
    form.setMessage('reply please');
    for (const email of ['sam', 'sam@example', 'sam @example.com', `${'x'.repeat(250)}@b.co`]) {
      form.setEmail(email);
      await form.send();
      expect(form.error, email).toBe("That email address doesn't look right.");
    }

    expect(submitFeedback).not.toHaveBeenCalled();
    expect(onsent).not.toHaveBeenCalled();
    expect(form.message).toBe('reply please');
  });

  it('drops the email error as soon as the address is edited', async () => {
    const form = createFeedbackForm(() => {});
    form.setMessage('reply please');
    form.setEmail('foo');
    await form.send();
    expect(form.error).toBe("That email address doesn't look right.");

    form.setEmail('foo@example.org');
    expect(form.error).toBe('');
  });

  it('keeps the message so the user can retry when the send fails', async () => {
    submitFeedback.mockRejectedValue(new Error('could not reach the server'));
    const onsent = vi.fn();
    const form = createFeedbackForm(onsent);
    form.setMessage('still here');
    await form.send();

    expect(form.message).toBe('still here');
    // The catalog's own sentence, with no system or server reason (English text) inside it.
    expect(form.error).toBe('Could not send that. Check your connection and try again.');
    expect(onsent).not.toHaveBeenCalled();
    expect(savedDraft()).toBe('still here');
  });

  it('asks the picker only for the slots that are still free', async () => {
    pickImages.mockResolvedValue([pngOfSize(64)]);
    const form = createFeedbackForm(() => {});

    await form.attachImages();
    expect(pickImages).toHaveBeenLastCalledWith(
      expect.objectContaining({ limit: MAX_ATTACHMENTS }),
    );

    await form.attachImages();
    expect(pickImages).toHaveBeenLastCalledWith(
      expect.objectContaining({ limit: MAX_ATTACHMENTS - 1 }),
    );
  });

  it('stops offering attachments at the cap', async () => {
    pickImages.mockResolvedValue([pngOfSize(64), pngOfSize(64), pngOfSize(64)]);
    const form = createFeedbackForm(() => {});
    await form.attachImages();

    expect(form.attachments).toHaveLength(MAX_ATTACHMENTS);
    expect(form.canAttach).toBe(false);

    await form.attachImages();
    expect(pickImages).toHaveBeenCalledTimes(1);
  });

  it('releases the preview url of a removed attachment', async () => {
    pickImages.mockResolvedValue([pngOfSize(64)]);
    const form = createFeedbackForm(() => {});
    await form.attachImages();
    form.removeAttachment(0);

    expect(globalThis.URL.revokeObjectURL).toHaveBeenCalledWith('blob:preview');
    expect(form.attachments).toHaveLength(0);
  });

  it('reports a picker failure without losing the message', async () => {
    pickImages.mockRejectedValue(new Error('picker exploded'));
    const form = createFeedbackForm(() => {});
    form.setMessage('kept');
    await form.attachImages();

    // The catalog's own sentence, with no system reason (English text) inside it.
    expect(form.error).toBe('Could not attach that image. Try a different one.');
    expect(form.message).toBe('kept');
  });

  it('reports an image that cannot be read or converted in the same sentence', async () => {
    const form = createFeedbackForm(() => {});
    // Tauri's file plugin rejects with a bare string.
    pickImages.mockRejectedValueOnce('failed to open file: No such file or directory (os error 2)');
    await form.attachImages();
    expect(form.error).toBe('Could not attach that image. Try a different one.');

    // A HEIC is converted to JPEG first; a decode failure is the browser's English text.
    pickImages.mockResolvedValueOnce([{ bytes: new ArrayBuffer(8), extension: 'heic' }]);
    await form.attachImages();
    expect(form.error).toBe('Could not attach that image. Try a different one.');
    expect(form.attachments).toHaveLength(0);
  });

  it('caps the message at the length the server accepts', () => {
    const form = createFeedbackForm(() => {});
    form.setMessage('a'.repeat(10_050));
    expect(form.message).toHaveLength(10_000);
  });
});
