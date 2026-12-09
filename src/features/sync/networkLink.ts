import { isTauri } from '$lib/platform';
import { invoke } from '$lib/platform/tauri/invoke';

// Whether any real network interface (not loopback, a tunnel, or a host-only
// virtual network) has an address, as of the last check. `navigator.onLine`
// cannot say: macOS WebKit counts any interface with an address, and Tailscale's
// tunnel keeps one with Wi-Fi off, so a sync to a Tailscale address just times
// out like a dead server. Only ever used to label a failure, never to skip a
// cycle, so a wrong answer cannot stop sync. → sync/network_link.rs
let linkUp = true;

export function networkLinkUp(): boolean {
  return linkUp;
}

// Every sync cycle waits on this answer; a slow or hung OS query must not hold one up.
const LINK_CHECK_TIMEOUT_MS = 1_000;

/** Re-asks the OS; an unanswerable or slow question counts as a link. */
export async function refreshNetworkLink(): Promise<boolean> {
  if (!isTauri) return (linkUp = true);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timedOut = new Promise<boolean>((resolve) => {
    timer = setTimeout(() => resolve(true), LINK_CHECK_TIMEOUT_MS);
  });
  try {
    linkUp = await Promise.race([invoke<boolean>('network_link_up'), timedOut]);
  } catch {
    linkUp = true;
  } finally {
    clearTimeout(timer);
  }
  return linkUp;
}
