package com.futo.notes.sync.hosted

import android.app.Activity
import uniffi.futo_notes_ffi.HostedSetupClientInterface

/**
 * The `direct` flavor sells on the web only and carries no Play services
 * (ADR 0007): no store purchase, nothing to restore. The `play` flavor's
 * sibling at the same name is Play Billing.
 */
object HostedStoreBilling {
    @Suppress("UNUSED_PARAMETER")
    fun purchase(activity: Activity): HostedStorePurchase? = null

    @Suppress("UNUSED_PARAMETER")
    fun onForeground(activity: Activity, makeSetup: () -> HostedSetupClientInterface?) = Unit
}
