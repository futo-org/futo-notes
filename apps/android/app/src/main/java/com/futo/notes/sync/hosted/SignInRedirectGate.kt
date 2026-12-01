package com.futo.notes.sync.hosted

/**
 * Hands each sign-in redirect the OS delivers to the wizard once.
 *
 * `MainActivity` routes a redirect from `onCreate` whatever its saved state
 * says, because a redirect can be what starts a process the phone killed while
 * the browser was in front. A recreation re-delivers the intent that created
 * the activity, though, so the activity keeps the last redirect it handed over
 * in its saved state ([handled]) and this gate refuses it the second time. A
 * build without hosted sync has no wizard to take a redirect, so it ignores
 * them rather than holding one forever.
 */
class SignInRedirectGate(
    private val enabled: Boolean,
    private val deliver: (String) -> Unit = HostedSignInRedirects::deliver,
) {
    /** The last redirect handed over; the activity saves and restores it. */
    var handled: String? = null

    fun offer(url: String) {
        if (!enabled || url == handled) return
        handled = url
        deliver(url)
    }
}
