package com.futo.notes.sync.hosted

import kotlinx.coroutines.launch

// Leaving a sign-in, and the debug-only way to finish one without a browser.
// The sign-in itself — the tab and the redirect — is in [HostedSetupModel].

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
