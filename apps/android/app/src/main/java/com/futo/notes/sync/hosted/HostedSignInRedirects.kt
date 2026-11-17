package com.futo.notes.sync.hosted

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * The sign-in redirect the OS just handed the app, until the hosted wizard
 * takes it.
 *
 * Process-wide because the redirect can arrive before any wizard exists: the
 * phone may have killed the app while the browser was in front, and the
 * redirect then starts a fresh process. Rust kept the sign-in in progress in
 * the Keystore, so the wizard that opens next finishes it.
 *
 * [MainActivity] delivers here from `onCreate`/`onNewIntent`, which run
 * **before** `onResume`. That ordering is what lets [CustomTabsAuthSheet] see
 * a waiting redirect when the app comes back to the front, and not mistake
 * the return for the person closing the tab.
 */
object HostedSignInRedirects {
    var pending by mutableStateOf<String?>(null)
        private set

    fun deliver(url: String) {
        pending = url
    }

    /** Hands the redirect over once; a second caller gets null. */
    fun take(): String? = pending.also { pending = null }
}
