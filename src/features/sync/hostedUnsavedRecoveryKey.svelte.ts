/**
 * Whether launch found a hosted recovery key the person has not yet confirmed
 * saving — after a quit or a crash on the save screen. The shell answers by
 * opening Settings at Sync, where the step read lands on that screen again.
 *
 * Module state, like `hostedWriteRefusal`, because the boot credential load
 * that learns it runs before any settings model exists. Rust decides the
 * fact (`HostedSetup::has_unsaved_recovery_key`); this holds it until the
 * shell has acted on it once.
 */
let unsavedAtLaunch = $state(false);

export function recordUnsavedRecoveryKeyAtLaunch(): void {
  unsavedAtLaunch = true;
}

export function unsavedRecoveryKeyAtLaunch(): boolean {
  return unsavedAtLaunch;
}

/**
 * Calls `open` once launch has found an unconfirmed key — the shell opening
 * Settings at Sync. Once: a later close is not a new launch. Call during a
 * component's setup, like any `$effect`.
 */
export function openOnUnsavedRecoveryKeyAtLaunch(open: () => void): void {
  $effect(() => {
    if (!unsavedAtLaunch) return;
    unsavedAtLaunch = false;
    open();
  });
}
