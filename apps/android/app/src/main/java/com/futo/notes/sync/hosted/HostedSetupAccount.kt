package com.futo.notes.sync.hosted

import com.futo.notes.localization.LocalizedMessage
import uniffi.futo_notes_ffi.BillingSource
import uniffi.futo_notes_ffi.EntitlementOutcome
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedPortalSurface
import uniffi.futo_notes_ffi.HostedPurchaseSurface
import uniffi.futo_notes_ffi.Region
import uniffi.futo_notes_ffi.RevokeOutcome

// The account's lifecycle and how it pays: the region, subscribing within what
// Rust's purchase rule allows, the portal, deletion with its re-authentication,
// restore, and the devices list (ADR 0014, decisions 4, 8, 9 and 10). The
// twin of iOS `HostedSetupModel+Account.swift`.

fun HostedSetupModel.chooseRegion(region: Region) {
    errorMessage = null
    proposedRegion = region
}

fun HostedSetupModel.cancelRegion() {
    proposedRegion = null
}

/**
 * Sends the region, once confirmed. A region already chosen (by another
 * device, say) is not a failure: Rust answers with the account as it is.
 */
suspend fun HostedSetupModel.confirmRegion() {
    val region = proposedRegion ?: return
    proposedRegion = null
    step { setup ->
        account = setup.chooseRegion(region.id)
        readStep(setup)
    }
}

/** What this build may offer on the subscribe step, from Rust's one rule. */
val HostedSetupModel.purchaseSurface: HostedPurchaseSurface?
    get() = billing?.let { purchaseSurfaceOf(it.rails) }

/**
 * The hosted website, by name, for where this build may not link to it: a
 * person types it into a browser themselves (ADR 0005, 0007).
 */
val HostedSetupModel.websiteName: String
    get() = runCatching { java.net.URI(serverUrl).host }.getOrNull() ?: serverUrl

suspend fun HostedSetupModel.subscribe() {
    if (purchaseSurface?.webCheckout != true) return
    step { setup ->
        val checkout = try {
            setup.beginCheckout()
        } catch (alreadySubscribed: HostedException.AlreadySubscribed) {
            readStep(setup)
            return@step
        }
        checkingOut = true
        shell.openAuthTab(checkout) { setup.cancelWait() }
        val outcome = try {
            setup.awaitEntitled()
        } finally {
            checkingOut = false
        }
        shell.closeAuthTab()
        when (outcome) {
            is EntitlementOutcome.Cancelled -> Unit
            is EntitlementOutcome.GaveUp -> {
                billing = outcome.status
                errorMessage = LocalizedMessage("sync.hosted.errors.checkoutGaveUp")
            }
            is EntitlementOutcome.Entitled -> readStep(setup)
        }
    }
}

/** Whether the subscribe step shows the store button (M5's hook). */
val HostedSetupModel.offersStorePurchase: Boolean
    get() = purchaseSurface?.play == true && storePurchase != null

suspend fun HostedSetupModel.purchaseInStore() {
    val purchase = storePurchase ?: return
    val status = billing ?: return
    if (!offersStorePurchase) return
    step { setup ->
        if (purchase.purchase(setup, status.storeAccountToken) != null) readStep(setup)
    }
}

/**
 * Reads the account again, for someone who subscribed somewhere this build
 * cannot link to and came back.
 */
suspend fun HostedSetupModel.checkSubscription() = step { setup -> readStep(setup) }

/**
 * A web subscriber manages it in the web portal where Rust's portal rule lets
 * this build link to it (`direct`, not `play`); anywhere else the card names
 * the website. Its own rule, not the checkout flag.
 */
val HostedSetupModel.mayOpenPortal: Boolean
    get() = billing?.source == BillingSource.WEB && portalSurface() == HostedPortalSurface.LINK_OUT

suspend fun HostedSetupModel.manageSubscription() {
    if (!mayOpenPortal) return
    step { setup -> shell.openAuthTab(setup.billingPortal()) {} }
}

/**
 * Schedules the account's deletion, after the card's confirmation. The
 * server wants a sign-in from the last ten minutes: when it says so, the
 * sign-in opens with `reauthenticate`, and the delete runs again once the
 * redirect lands.
 */
suspend fun HostedSetupModel.deleteAccount() {
    var needsSignIn = false
    step { setup ->
        try {
            setup.deleteAccount()
            readStep(setup)
        } catch (e: HostedException.ReauthenticationRequired) {
            needsSignIn = true
        }
    }
    if (!needsSignIn) return
    beginSignIn(reauthenticate = true)
}

suspend fun HostedSetupModel.restoreAccount() = step { setup ->
    account = setup.restoreAccount()
    readStep(setup)
}

suspend fun HostedSetupModel.openDevices() = step { setup ->
    devices = setup.sessions()
    screen = HostedScreen.DEVICES
}

/**
 * Signs one device out. This device's own session signs this device out
 * exactly as Sign out does, and the wizard goes back to sign-in.
 */
suspend fun HostedSetupModel.revokeDevice(id: String) = step { setup ->
    when (revokeEffect(setup, id)) {
        RevokeOutcome.SIGNED_OUT -> readStep(setup)
        RevokeOutcome.REVOKED -> devices = setup.sessions()
    }
}
