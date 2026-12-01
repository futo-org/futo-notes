package com.futo.notes.sync.hosted

import android.app.Activity
import android.util.Log
import java.lang.ref.WeakReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.HostedSetupClientInterface
import uniffi.futo_notes_ffi.hostedSubscriptionProductId

/**
 * The `play` flavor's store: one Play Billing connection for the process,
 * shared by the subscribe step and the start-of-app restore. The `direct`
 * flavor's sibling at the same name has none (ADR 0007).
 */
object HostedStoreBilling {
    private var current: WeakReference<Activity>? = null
    private var makeSetup: (() -> HostedSetupClientInterface?)? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var live: PlayHostedPurchase? = null

    /** The subscribe step's purchase, launched from [activity]. */
    fun purchase(activity: Activity): HostedStorePurchase {
        current = WeakReference(activity)
        return live(activity)
    }

    /**
     * Every time the app comes to the front: everything this Google account
     * holds goes to the server again (restore), so a purchase whose
     * submission a crash or a lost network cut off is still bound, and
     * acknowledged by the server inside Play's three days. [makeSetup] is
     * this vault's hosted setup, or null when none is signed in.
     */
    fun onForeground(activity: Activity, makeSetup: () -> HostedSetupClientInterface?) {
        current = WeakReference(activity)
        this.makeSetup = makeSetup
        submitHeld(null, activity)
    }

    private fun submitHeld(purchases: List<PlayPurchase>?, activity: Activity?) {
        val setupFor = makeSetup ?: return
        val purchase = live ?: activity?.let(::live) ?: return
        scope.launch {
            val setup = withContext(Dispatchers.IO) { setupFor()?.takeIf { it.session() != null } }
                ?: return@launch
            if (purchase.submitHeld(setup, purchases)) HostedStoreEvents.billingChanged()
        }
    }

    private fun live(activity: Activity): PlayHostedPurchase = live ?: PlayHostedPurchase(
        port = LivePlayBilling(
            activity,
            activity = { current?.get() },
            unsolicited = { purchases -> submitHeld(purchases, null) },
        ),
        productId = hostedSubscriptionProductId(),
        log = { Log.w("FutoHosted", it) },
    ).also { live = it }
}
