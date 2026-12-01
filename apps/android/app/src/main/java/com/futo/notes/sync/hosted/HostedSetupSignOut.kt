package com.futo.notes.sync.hosted

// Leaving the account on this device: Sign out from the account card, and
// "Forget this vault" from the sign-in screen. Both are one Rust sequence each,
// run through the app's SyncManager ([HostedSetupModel.signOutEffect],
// [HostedSetupModel.forgetEffect]); the twin of iOS `HostedSetupModel.signOut`
// and `forgetVault`.

/**
 * Called only after the confirmation dialog the account card owns.
 *
 * Then the Custom Tab the person signs in with opens the page that signs that
 * browser out of the FUTO account too: the identity provider has no logout
 * endpoint, so otherwise the next sign-in would walk straight back in. It
 * hands the browser back on [HostedSetupModel.returnUri], which pops the tab.
 * Best-effort — no browser, or a person who closes the tab, leaves this device
 * exactly as signed out.
 */
suspend fun HostedSetupModel.signOut() {
    deleteAfterSignIn = false
    cancelPairing()
    closeScanner()
    recoveryKey = null
    recoveryKeyReplaced = false
    step { setup ->
        signOutEffect(setup)
        runCatching { shell.openAuthTab(setup.signedOutPage(returnUri())) {} }
            .onFailure { log("opening the FUTO account sign-out page failed: $it") }
        readStep(setup)
    }
}

/**
 * The FUTO account's own management page, for the account this device is
 * signed in to, in the same Custom Tab as sign-in so it finds that session.
 * Its Done button hands the browser back on [HostedSetupModel.returnUri].
 */
suspend fun HostedSetupModel.manageFutoAccount() {
    val sub = account?.sub?.takeIf { it.isNotEmpty() } ?: return
    step { setup -> shell.openAuthTab(setup.accountPage(sub, returnUri())) {} }
}

/**
 * "Forget this vault", after the screen's confirmation: Rust forgets this
 * vault's key, the account it belongs to and every token in one sequence
 * and demotes its sync state; the notes stay. How a device revoked from
 * another one — which keeps its key, and so refuses any other account —
 * signs in to a different account.
 */
suspend fun HostedSetupModel.forgetVault() = step { setup ->
    forgetEffect(setup)
    readStep(setup)
}
