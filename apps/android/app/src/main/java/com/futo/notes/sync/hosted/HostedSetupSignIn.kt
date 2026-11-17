package com.futo.notes.sync.hosted

import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.HostedSetupClientInterface

// Starting a sign-in in a browser tab, finishing it from its redirect, leaving
// one, and the debug-only way to finish one without a browser.

suspend fun HostedSetupModel.signIn() = beginSignIn(reauthenticate = false)

/**
 * Starts a sign-in and opens it in a browser tab. Rust keeps the sign-in
 * in progress in the Keystore before it answers, so the redirect can land
 * in this process or a later one ([HostedSignInRedirects]).
 */
internal suspend fun HostedSetupModel.beginSignIn(reauthenticate: Boolean) {
    // A re-authentication is only ever asked for by a delete, and the
    // delete belongs to that one tab: armed once the tab is open, taken by
    // the redirect that answers it, so no later sign-in can run it.
    deleteAfterSignIn = false
    step { setup ->
        val url = setup.beginSignIn(redirectUri(), reauthenticate)
        signingIn = true
        deleteAfterSignIn = reauthenticate
        // Leaving the tab without a redirect is the person closing it:
        // nothing will finish this sign-in, so Rust forgets it.
        shell.openAuthTab(url) {
            signingIn = false
            deleteAfterSignIn = false
            effectScope.launch { runCatching { setup.cancelSignIn() } }
        }
    }
}

/**
 * Finishes a sign-in as a test user without a browser — debug builds
 * only. [redirectFor] walks the mock identity provider's
 * `/test/authorize?sub=`; the release source set compiles a sibling that
 * refuses.
 */
suspend fun HostedSetupModel.debugSignIn(redirectFor: suspend (String) -> String) {
    shell.closeAuthTab()
    signingIn = false
    val deleting = takeDeleteAfterSignIn()
    step { setup ->
        val start = setup.beginSignIn(redirectUri(), deleting)
        setup.completeSignIn(redirectFor(start), shell.deviceName())
        afterSignIn(setup, deleting)
    }
}

/** The person pressed Cancel on the screen rather than leaving the tab. */
fun HostedSetupModel.cancelWaiting() {
    val current = setup
    if (signingIn && current != null) {
        effectScope.launch { runCatching { current.cancelSignIn() } }
    }
    current?.cancelWait()
    shell.closeAuthTab()
    signingIn = false
    checkingOut = false
    deleteAfterSignIn = false
}

/**
 * Hands the redirect to Rust, which checks it is this device's and swaps
 * its code for a session. Then a delete waiting on this sign-in runs.
 */
suspend fun HostedSetupModel.completeSignIn(callbackUrl: String) {
    signingIn = false
    val deleting = takeDeleteAfterSignIn()
    step { setup ->
        setup.completeSignIn(callbackUrl, shell.deviceName())
        afterSignIn(setup, deleting)
    }
}

/**
 * Whether the sign-in being completed is a delete's re-authentication,
 * disarming it either way: whatever the redirect brings, it is spent.
 */
internal fun HostedSetupModel.takeDeleteAfterSignIn(): Boolean = deleteAfterSignIn.also { deleteAfterSignIn = false }

internal suspend fun HostedSetupModel.afterSignIn(setup: HostedSetupClientInterface, deleting: Boolean) {
    if (deleting) setup.deleteAccount()
    readStep(setup)
}
