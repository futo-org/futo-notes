package com.futo.notes.sync

import android.annotation.SuppressLint
import android.content.ContentResolver
import android.os.Build
import android.provider.Settings
import uniffi.futo_notes_ffi.setDeviceIdentity

/**
 * What this phone calls itself: on the other device's QR-pairing confirmation,
 * and on the server's Devices & access list.
 *
 * `Settings.Global.DEVICE_NAME` is the name a person actually set (About
 * phone → Device name); it is unset on plenty of devices, and reading it is
 * best-effort — a locked-down ROM can refuse — so the model name is the
 * fallback. Either is an honest answer, and neither is worth a crash. The
 * OS follows in brackets ("Pixel 9 (Android)"), as on every platform, so a
 * devices list holding phones and laptops tells them apart.
 */
fun deviceDisplayName(resolver: ContentResolver): String {
    val chosen = try {
        Settings.Global.getString(resolver, Settings.Global.DEVICE_NAME)
    } catch (_: SecurityException) {
        null
    }
    return "${chosen?.takeIf { it.isNotBlank() } ?: Build.MODEL} (Android)"
}

/**
 * Name this device for every later sync login, so the server keeps one session
 * row per phone and Devices & access can say which one it is. `ANDROID_ID` is
 * per app signing key and user, which is exactly "this install on this phone".
 * Called once, before the first login (contract: device identity).
 */
@SuppressLint("HardwareIds")
fun announceDeviceIdentity(resolver: ContentResolver) {
    val id = runCatching { Settings.Secure.getString(resolver, Settings.Secure.ANDROID_ID) }
        .getOrNull()
        .orEmpty()
    setDeviceIdentity(deviceDisplayName(resolver), id)
}
