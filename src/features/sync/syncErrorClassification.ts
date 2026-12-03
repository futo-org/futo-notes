import { errorText } from '$shared/errorText';
import type { LocalizedMessage } from '$shared/localization';
import { sessionState } from './syncSessionState';

// `read:` is the live event stream dropping mid-read (closed, idle timeout,
// body error); the loop reconnects on its own (connected_stream.rs).
const RUST_TRANSPORT_ERROR =
  /^transport error:|^read: |error sending request|error trying to connect|connection refused|dns error|operation timed out|network is unreachable/i;
const HTTP_STATUS_ERROR = /\bHTTP\s+\d{3}\b/i;

export type SyncErrorClass = 'transient' | 'actionable';

/** rustls prefixes every certificate rejection this way, whatever the
 * verifier's reason (sync.md). The connection worked; trust did not, so it is
 * never a transport blip to wait out. */
export function isCertificateRejection(error: unknown): boolean {
  const message = errorText(error);
  return message.includes('invalid peer certificate');
}

function isTransportError(error: unknown): boolean {
  const message = errorText(error);
  if (HTTP_STATUS_ERROR.test(message) || isCertificateRejection(message)) return false;
  return (
    (error instanceof TypeError && /failed to fetch|load failed|networkerror/i.test(message)) ||
    RUST_TRANSPORT_ERROR.test(message)
  );
}

// The OS saying the device has no network at all, rather than that one server
// is down: no route out (macOS/Linux `Network is unreachable`, `Network is
// down`; Windows `...attempted to an unreachable network`) or no name resolution.
// A refused or timed-out connection is not here — that can be the server.
const NO_NETWORK_ERROR = /dns error|network is unreachable|unreachable network|network is down/i;

/** The failure means this device is offline. The browser's own signal cannot
 * be trusted for that: macOS WebKit keeps `navigator.onLine` true while any
 * interface has an address, and a VPN tunnel (Tailscale) keeps one with Wi-Fi off. */
export function isNoNetworkError(error: unknown): boolean {
  return isTransportError(error) && NO_NETWORK_ERROR.test(errorText(error));
}

export function classifySyncError(error: unknown): SyncErrorClass {
  return isTransportError(error) ? 'transient' : 'actionable';
}

export function syncErrorDedupeKey(error: unknown): string {
  if (isTransportError(error)) return 'transport';
  return errorText(error);
}

export function isRecoverableSessionError(error: unknown): boolean {
  const message = errorText(error);
  return (
    message.includes('collection-gone') ||
    message.startsWith('auth:') ||
    /\bHTTP 401\b/i.test(message) ||
    /\b401 Unauthorized\b/i.test(message)
  );
}

/**
 * The hosted refusals no retry changes, by the `SyncErrorKind` message Rust
 * sends (crates/futo-notes-sync/src/sync/outcome.rs): the person has to
 * restore the account, choose a region, or sign in again. The live loop stops
 * on the same three (`classify_cycle_error`).
 */
const HOSTED_STOPS = [
  { message: 'this account is scheduled for deletion', path: 'sync.errors.accountPendingDeletion' },
  { message: 'choose a storage region first', path: 'sync.hosted.errors.noRegion' },
  { message: 'signed out of FUTO; sign in again', path: 'sync.hosted.errors.signInAgain' },
] as const;

/**
 * Why sync cannot go on until the person acts, or `null` when a later cycle
 * may succeed by itself. Besides the three refusals above, a hosted session
 * the server no longer accepts (a 401 after this device was signed out
 * elsewhere, or the account was deleted) is one: a hosted vault has no
 * password to sign in again with, so only the person can.
 */
export function syncStopReason(error: unknown): LocalizedMessage | null {
  const message = errorText(error);
  const stop = HOSTED_STOPS.find((entry) => message.includes(entry.message));
  if (stop) return { path: stop.path };
  if (isRecoverableSessionError(error) && sessionState.hostedSavedVault) {
    return { path: 'sync.hosted.errors.signInAgain' };
  }
  return null;
}
