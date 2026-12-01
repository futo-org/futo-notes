package com.futo.notes

/**
 * Where a VIEW intent delivered to [MainActivity] goes.
 *
 * Two schemes reach the app: this build's hosted sign-in redirect
 * (`tech.futo.notes`, or `tech.futo.notes.dev` in a dev build — ADR 0014,
 * decision 1) and the license's `futonotes` link. They are told apart by
 * scheme alone, here, and nothing else about the URL is judged: Rust's
 * `complete_sign_in` checks the redirect is this device's, and the license
 * crate decides what a `futonotes` link means. Before this, every VIEW intent
 * went to the license handler, which would have dropped a sign-in redirect on
 * the floor.
 */
sealed interface IntentRoute {
    data class HostedSignIn(val url: String) : IntentRoute
    data class License(val url: String) : IntentRoute
    data object None : IntentRoute
}

/**
 * [hostedScheme] is this build's redirect scheme, from the engine's
 * `hostedRedirectUri`; a redirect for the other build's scheme is not this
 * app's and goes nowhere. [hostedReturn] is the engine's `hostedReturnUri`:
 * an account page (signing the browser out, managing the account) handing
 * the browser back. Arriving is all it does — the redirect activity has
 * already brought the app back over the tab — so it goes nowhere either,
 * and never reaches the wizard as a sign-in to complete.
 */
fun intentRouteOf(action: String?, data: String?, hostedScheme: String, hostedReturn: String): IntentRoute {
    if (action != android.content.Intent.ACTION_VIEW || data.isNullOrEmpty()) return IntentRoute.None
    val scheme = data.substringBefore(':', missingDelimiterValue = "")
    return when {
        data.substringBefore('?').equals(hostedReturn, ignoreCase = true) -> IntentRoute.None
        scheme.equals(hostedScheme, ignoreCase = true) -> IntentRoute.HostedSignIn(data)
        scheme.startsWith("tech.futo.notes", ignoreCase = true) -> IntentRoute.None
        else -> IntentRoute.License(data)
    }
}
