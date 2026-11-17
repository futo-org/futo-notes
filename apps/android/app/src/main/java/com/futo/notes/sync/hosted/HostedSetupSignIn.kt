package com.futo.notes.sync.hosted

import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.HostedSetupClientInterface

// Finishing a sign-in from its redirect, leaving one, and the debug-only way to
// finish one without a browser. Starting it — the tab — is in [HostedSetupModel].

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
