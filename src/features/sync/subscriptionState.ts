import { localizedRelativeTime, type LocalizedMessage } from '$shared/localization';

import type { BillingSourceOutput, BillingStatusOutput } from './syncContract.generated';

/**
 * The subscription, in words.
 *
 * `status` is the server's word for the subscription that entitles the
 * account (`active`, `grace`, `on_hold`, `expired`, `revoked`), carried
 * through Rust verbatim, so this is where it becomes a sentence a person
 * reads. An unrecognized status falls back to the entitlement — the one field
 * that is always meaningful — rather than showing the raw word.
 *
 * An account in a store's billing grace period says when sync stops, because
 * that is the only part of this a person can still act on.
 */
export function subscriptionStateMessage(billing: BillingStatusOutput): LocalizedMessage {
  switch (billing.status) {
    case 'active':
      return { path: 'sync.hosted.account.state.active' };
    case 'grace':
    case 'on_hold':
      return pastDue(billing.graceUntil);
    case 'expired':
    case 'revoked':
      return { path: 'sync.hosted.account.state.expired' };
    case null:
      return { path: 'sync.hosted.account.state.none' };
    default:
      return billing.entitled
        ? { path: 'sync.hosted.account.state.active' }
        : { path: 'sync.hosted.account.state.none' };
  }
}

/**
 * Where the subscription was bought, which is also where it is managed; `null`
 * for an account that never subscribed.
 */
export function subscriptionSourceMessage(
  source: BillingSourceOutput | null,
): LocalizedMessage | null {
  switch (source) {
    case 'web':
      return { path: 'sync.hosted.account.source.web' };
    case 'appStore':
      return { path: 'sync.hosted.account.source.appStore' };
    case 'play':
      return { path: 'sync.hosted.account.source.play' };
    case null:
      return null;
  }
}

/**
 * The hosted website as a person types it into a browser, for where a build
 * names it rather than linking to it: the host, and its port when the address
 * has one other than its scheme's default.
 */
export function hostedWebsiteName(serverUrl: string): string {
  return URL.canParse(serverUrl) ? new URL(serverUrl).host || serverUrl : serverUrl;
}

function pastDue(graceUntil: string | null): LocalizedMessage {
  const when = graceUntil ? Date.parse(graceUntil) : Number.NaN;
  if (Number.isNaN(when)) return { path: 'sync.hosted.account.state.pastDueNoDate' };
  return {
    path: 'sync.hosted.account.state.pastDue',
    arguments: { when: localizedRelativeTime(when) },
  };
}
