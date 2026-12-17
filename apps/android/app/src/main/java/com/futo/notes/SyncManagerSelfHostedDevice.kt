package com.futo.notes

/**
 * Whether this device is using a self-hosted server, which is when the Sync
 * screen opens on the "Use my own server" panel rather than on the "Log in
 * with FUTO" prompt. A connected self-hosted session or a saved password identifies a
 * self-hosted device, including before a relaunch has reconnected.
 * Mirrors iOS `SyncManager.usesSelfHostedServer`.
 */
internal fun SyncManager.Companion.usesSelfHostedServer(
    connected: Boolean,
    mode: SyncManager.SessionMode?,
    hasStoredPassword: Boolean,
): Boolean {
    if (connected && mode == SyncManager.SessionMode.SELF_HOSTED) return true
    return hasStoredPassword
}
