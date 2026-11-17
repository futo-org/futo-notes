import { awaitPairing, beginPairing, cancelHostedWait } from '$lib/platform/tauri';
import { hostedErrorVariant } from '$features/sync/hostedSyncErrors';

import type { PairingState } from './hostedSyncScreens';

/**
 * The scan door on the device being set up: the code it shows and how the
 * wait for the other device ended. Desktop only ever shows a code; the phone
 * does the scanning (ADR 0014, decision 6).
 */
export class HostedPairing {
  state = $state<PairingState>('idle');
  /** The string to draw as a QR code, straight from Rust. Non-null only
      while a live code is on screen. */
  payload = $state<string | null>(null);
  /** RFC 3339, the relay's own deadline — what the countdown counts to. */
  expiresAt = $state<string | null>(null);

  /**
   * Opens a pairing and shows its code until the other device answers.
   *
   * One call covers the whole wait: Rust mints the one-time keypair, publishes
   * the public half to the relay, and polls for the sealed vault key until the
   * relay's own five minutes are up. What comes back decides the state, which
   * is why nothing here has its own timer — the countdown on screen only
   * describes this deadline, it does not enforce it. `readStep` is the
   * wizard's own re-read, run once the key has arrived.
   */
  async show(readStep: () => Promise<void>): Promise<void> {
    this.state = 'idle';
    this.payload = null;
    const code = await beginPairing();
    this.payload = code.payload;
    this.expiresAt = code.expiresAt;
    this.state = 'waiting';
    try {
      const outcome = await awaitPairing();
      this.payload = null;
      if (outcome.kind === 'cancelled') {
        this.state = 'idle';
        return;
      }
      // The key arrived and is kept: this device is unlocked. Said here
      // rather than after the step read, so the code's disappearance is
      // explained while that read is in flight.
      this.state = 'received';
      await readStep();
    } catch (cause) {
      this.payload = null;
      const kind = hostedErrorVariant(cause)?.kind;
      // A person who declined on their phone sent nothing, so this is also
      // what declining looks like from here. The copy says so rather than
      // claiming to know which happened.
      if (kind === 'pairingExpired') {
        this.state = 'expired';
        return;
      }
      if (kind === 'pairingRefused' || kind === 'pairingAlreadyKeyed') {
        this.state = 'refused';
        return;
      }
      this.state = 'idle';
      throw cause;
    }
  }

  /**
   * Stops waiting and puts the three doors back. The code itself stays live on
   * the relay until it ages out — there is no way to withdraw one — so showing
   * a code again mints a new one rather than resuming this.
   */
  async cancel(): Promise<void> {
    if (this.state === 'waiting') await cancelHostedWait();
    this.reset();
  }

  /** Back to the three doors, as a sign-out leaves them. */
  reset(): void {
    this.state = 'idle';
    this.payload = null;
    this.expiresAt = null;
  }
}
