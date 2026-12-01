import type { ReturnPageInput } from '$lib/platform/tauri';
import { desktopLocalization, localizedText } from '$shared/localization';

/** What the browser shows when it comes back to this app, in its language. */
export function returnPage(): ReturnPageInput {
  return {
    lang: desktopLocalization.effectiveLanguage.tag,
    title: localizedText('sync.hosted.signIn.returnPage.title'),
    body: localizedText('sync.hosted.signIn.returnPage.body'),
  };
}
