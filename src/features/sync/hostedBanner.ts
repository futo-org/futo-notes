/**
 * What the sync screen says when the server refused a write.
 *
 * One function because two things read it: the settings section a person
 * looks at, and `window.__testSync`, which is how the cross-platform suite
 * asserts on the banner a scenario produced. Written more than once it would
 * be more than one rule, and the one the tests proved would not be the one
 * that shipped.
 *
 * The same rule exists in Swift and Kotlin — the shells each keep their own
 * last refusal — and the three are registered together in
 * `scripts/drift-registry.json` as `hosted-sync-banner-rule`.
 */

import type { WriteRefusalOutput } from './syncContract.generated';

export type HostedBanner = 'none' | 'syncPaused';

/**
 * "Sync paused, subscribe" once a write has been refused for want of a
 * subscription, and nothing before that.
 *
 * `writeRefusal` is the last cycle's own answer — Rust's reading of the
 * `402 subscription_required` the server returned (`futo_notes_sync::
 * WriteRefusal`), which arrives the moment the refused cycle ends. It is the
 * only input on purpose: a lapsed account with a vault unlocks and reads
 * first, and is told about the subscription when it actually tries to write
 * (ADR 0014, decision 3). It is not a latch either: the next cycle replaces
 * it, so subscribing clears the banner on its own.
 *
 * `onAccountScreen` is false anywhere before the wizard has finished: a banner
 * about refused writes on the screen where a person is still choosing a vault
 * password would be answering a question nobody has asked yet — and it is what
 * keeps a refusal from one account's cycle off the sign-in screen of the next.
 */
export function hostedBanner(
  onAccountScreen: boolean,
  writeRefusal: WriteRefusalOutput | null,
): HostedBanner {
  return onAccountScreen && writeRefusal === 'subscriptionRequired' ? 'syncPaused' : 'none';
}
