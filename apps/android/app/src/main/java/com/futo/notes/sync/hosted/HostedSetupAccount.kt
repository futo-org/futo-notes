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
    get() = hostedWebsiteName(serverUrl)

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

/**
 * Whether the subscribe step shows the Play button: Rust's rule allows it,
 * and the product loaded, so its price can stand beside it.
 */
val HostedSetupModel.offersStorePurchase: Boolean
    get() = purchaseSurface?.play == true && storeOffer != null

/**
 * The rule lets this build sell through Play but the product did not load, so
 * the step says the store cannot sell it right now rather than leaving no way
 * forward unexplained.
 */
val HostedSetupModel.storeOfferMissing: Boolean
    get() = purchaseSurface?.play == true && storePurchase != null && storeOffer == null && !busy

/** A subscription bought on Play is managed in Play, which this build can open. */
val HostedSetupModel.managesInStore: Boolean
    get() = billing?.source == BillingSource.PLAY && storePurchase != null

internal suspend fun HostedSetupModel.loadStoreOffer() {
    val purchase = storePurchase ?: return
    if (storeOffer != null || purchaseSurface?.play != true) return
    storeOffer = purchase.loadOffer()
}

suspend fun HostedSetupModel.purchaseInStore() {
    val purchase = storePurchase ?: return
    val status = billing ?: return
    if (!offersStorePurchase) return
    step { setup ->
        when (val outcome = purchase.purchase(setup, status.storeAccountToken)) {
            is StorePurchaseOutcome.Submitted -> {
                billing = outcome.status
                readStep(setup)
            }
            StorePurchaseOutcome.Pending ->
                shell.announce(LocalizedMessage("sync.hosted.subscribe.store.pending"))
            StorePurchaseOutcome.Cancelled -> Unit
        }
    }
}

/**
 * Reads the account again, for someone who subscribed somewhere this build
 * cannot link to and came back. On Play it first hands this Google account's
 * subscription to the server again — Restore — so a purchase whose submission
 * never arrived, or one owned by another FUTO account, says so here.
 */
suspend fun HostedSetupModel.checkSubscription() = step { setup ->
    val purchase = storePurchase
    if (purchase != null && purchaseSurface?.play == true) {
        purchase.restore(setup)?.let { billing = it }
    }
    readStep(setup)
}

/** Reads the account again after a store purchase reached the server elsewhere. */
suspend fun HostedSetupModel.rereadAccount() = step { setup -> readStep(setup) }

/**
 * A web subscriber manages it in the web portal where Rust's portal rule lets
 * this build link to it (`direct`, not `play`); anywhere else the card names
 * the website. Its own rule, not the checkout flag.
 */
val HostedSetupModel.mayOpenPortal: Boolean
    get() = billing?.source == BillingSource.WEB && portalSurface() == HostedPortalSurface.LINK_OUT

suspend fun HostedSetupModel.manageSubscription() {
    if (managesInStore) {
        storePurchase?.manage()
        return
    }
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
