package com.futo.notes.sync.hosted

import com.futo.notes.localization.LocalizedMessage

/**
 * Creates the vault. No password: Rust makes the vault key and a recovery
 * key, keeps the recovery key in the secret store until it is confirmed, and
 * the step read that follows lands on the save screen.
 */
suspend fun HostedSetupModel.createVault() = step { setup ->
    setup.createVault()
    readStep(setup)
}

/**
 * Issues a new recovery key and shows it on the same save screen the wizard
 * uses — the old one has stopped working by the time it appears.
 */
suspend fun HostedSetupModel.newRecoveryKey() = step { setup ->
    setup.newRecoveryKey()
    readStep(setup)
}

fun HostedSetupModel.copyRecoveryKey() {
    val key = recoveryKey ?: return
    shell.copyToClipboard(key)
    if (!shell.confirmsCopies) shell.announce(LocalizedMessage("sync.hosted.recoveryKey.copied"))
}

/** Shares the key and nothing else, so it pastes straight into unlock. */
fun HostedSetupModel.shareRecoveryKey() {
    val key = recoveryKey ?: return
    shell.share(key)
}

/**
 * The person ticked that they saved the key. Rust forgets it, and the step
 * read lands on `Ready`, which starts the first sync as every door does.
 */
suspend fun HostedSetupModel.confirmRecoveryKeySaved() = step { setup ->
    setup.confirmRecoveryKeySaved()
    readStep(setup)
}

suspend fun HostedSetupModel.unlockWithRecoveryKey(typed: String) = step { setup ->
    setup.unlockWithRecoveryKey(typed)
    readStep(setup)
}

/**
 * Moves the unlock screen to another door, stopping a live pairing wait on
 * the way out. A code that is already on the relay cannot be withdrawn, so
 * leaving abandons it rather than resuming it.
 */
fun HostedSetupModel.chooseDoor(door: UnlockDoor) {
    if (unlockDoor == UnlockDoor.SCAN && door != UnlockDoor.SCAN) cancelPairing()
    unlockDoor = door
}
