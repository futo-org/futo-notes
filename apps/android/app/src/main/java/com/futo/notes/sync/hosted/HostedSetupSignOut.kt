package com.futo.notes.sync.hosted

// Leaving the account on this device: Sign out from the account card, and
// "Forget this vault" from the sign-in screen. Both are one Rust sequence each,
// run through the app's SyncManager ([HostedSetupModel.signOutEffect],
// [HostedSetupModel.forgetEffect]); the twin of iOS `HostedSetupModel.signOut`
// and `forgetVault`.

/** Called only after the confirmation dialog the account card owns. */
suspend fun HostedSetupModel.signOut() {
    deleteAfterSignIn = false
    cancelPairing()
    closeScanner()
    recoveryKey = null
    recoveryKeyReplaced = false
    step { setup ->
        signOutEffect(setup)
        readStep(setup)
    }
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
