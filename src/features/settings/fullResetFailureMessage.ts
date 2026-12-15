import { localizedText } from '$shared/localization';

/**
 * `local_notes_reset`'s rejection when the reset removed what it could (Rust `ResetFailure`).
 * `notesLeft` is null when a folder left could not be read, so no count is exact.
 */
interface IncompleteResetFailure {
  kind: 'incomplete';
  notesLeft: number | null;
}

export interface FullResetFailureMessage {
  title: string;
  details: string[];
}

function isIncompleteResetFailure(cause: unknown): cause is IncompleteResetFailure {
  if (typeof cause !== 'object' || cause === null) return false;
  const { kind, notesLeft } = cause as { kind?: unknown; notesLeft?: unknown };
  return kind === 'incomplete' && (notesLeft === null || typeof notesLeft === 'number');
}

/** What a failed Full reset tells the person: how many notes are left, and what to do. */
export function fullResetFailureMessage(cause: unknown): FullResetFailureMessage {
  if (!isIncompleteResetFailure(cause)) {
    return { title: localizedText('settings.danger.failed'), details: [] };
  }
  return {
    title: localizedText('settings.danger.incomplete.title'),
    details: [
      // An unknown count reads as the =0 line, which names no number.
      localizedText('settings.danger.incomplete.notesLeft', { count: cause.notesLeft ?? 0 }),
      localizedText('settings.danger.incomplete.desktop.cause'),
      localizedText('settings.danger.incomplete.desktop.steps'),
    ],
  };
}
