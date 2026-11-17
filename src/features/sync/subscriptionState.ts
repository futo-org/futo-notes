import { localizedRelativeTime, type LocalizedMessage } from '$shared/localization';

import type { BillingStatusOutput } from './syncContract.generated';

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

function pastDue(graceUntil: string | null): LocalizedMessage {
  const when = graceUntil ? Date.parse(graceUntil) : Number.NaN;
  if (Number.isNaN(when)) return { path: 'sync.hosted.account.state.pastDueNoDate' };
  return {
    path: 'sync.hosted.account.state.pastDue',
    arguments: { when: localizedRelativeTime(when) },
  };
}
