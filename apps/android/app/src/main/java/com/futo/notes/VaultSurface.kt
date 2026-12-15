package com.futo.notes

import com.futo.notes.storage.StorageSwitchPlan

internal data class VaultSurfaceState(
    val renderShell: Boolean,
    val showMovingOverlay: Boolean,
)

internal fun vaultSurfaceState(
    hasStore: Boolean,
    needsRegrant: Boolean,
    storageSwitching: Boolean,
): VaultSurfaceState = VaultSurfaceState(
    renderShell = hasStore,
    showMovingOverlay = hasStore && storageSwitching && !needsRegrant,
)

/** A storage switch waiting on the user's confirmation: a copy into an empty
 *  or matching destination ([StorageSwitchPlan.Migrate]) or opening a folder as it is
 *  ([StorageSwitchPlan.OpenExisting]). [endsSync]: a self-hosted password
 *  is saved, which opening the folder forgets. */
internal data class PendingStorageSwitch(
    val choice: StorageFolderChoice,
    val plan: StorageSwitchPlan,
    val endsSync: Boolean,
    val requiresExistingFolder: Boolean,
)
