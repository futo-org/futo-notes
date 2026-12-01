package com.futo.notes.sync.hosted

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import com.futo.notes.browser.hasCustomTabsProvider
import com.futo.notes.browser.openInCustomTab

/**
 * The browser surface for hosted sign-in, checkout, and the customer portal
 * (ADR 0003, decision 1): a Chrome Custom Tab over the app, keeping the
 * browser's own cookies so an existing FUTO session is one tap. An embedded
 * WebView was rejected — isolated cookies make every login a typed one, and
 * identity providers block them.
 *
 * A sign-in comes back through this build's redirect scheme: the browser
 * opens [HostedSignInRedirectActivity], which pops the tab and hands the URL
 * to [HostedSignInRedirects] before this activity resumes. Checkout and the
 * portal return nothing; the app asks the server what happened
 * (`awaitEntitled`). Either way the tab itself reports only the person coming
 * back to the app, which [onAppPaused]/[onAppResumed] detect — and a return
 * with a redirect waiting is the sign-in finishing, never a dismissal.
 *
 * **Fallback.** A device with no Custom Tabs provider — a bare emulator image,
 * a de-Googled phone whose browser does not implement the service — gets a
 * plain `ACTION_VIEW`. The person's journey is identical; only the chrome
 * differs. A device with no browser at all raises [ActivityNotFoundException],
 * which the wizard reports as a sentence.
 */
class CustomTabsAuthSheet(private val activity: Activity) {
    private enum class Phase {
        /** Nothing open. */
        IDLE,

        /** A tab was launched; we have not left the app yet. */
        LAUNCHED,

        /** We are behind the browser. The next resume is the person's return. */
        IN_BROWSER,
    }

    private var phase = Phase.IDLE
    private var onDismiss: (() -> Unit)? = null

    /** True when this device has no Custom Tabs provider, so [open] uses `ACTION_VIEW`. */
    fun hasCustomTabsProvider(): Boolean =
        hasCustomTabsProvider(activity)

    @Throws(ActivityNotFoundException::class)
    fun open(url: String, onDismiss: () -> Unit) {
        this.onDismiss = onDismiss
        phase = Phase.LAUNCHED
        try {
            openInCustomTab(activity, url)
        } catch (e: ActivityNotFoundException) {
            phase = Phase.IDLE
            this.onDismiss = null
            throw e
        }
    }

    /**
     * Bring the app back in front of the tab because the outcome already
     * arrived. A Custom Tab launches into the caller's task, so re-launching
     * this activity with CLEAR_TOP **and** SINGLE_TOP pops it: the pair is what
     * resumes the existing activity through `onNewIntent` instead of destroying
     * and recreating it, which would take the wizard with it.
     *
     * **Best effort, by the platform's rules.** Android refuses a background
     * activity start ("Background activity launch blocked", `goo.gle/android-bal`)
     * when the app has had no visible window for a while, which is exactly the
     * case when someone lingers on the sign-in page. Nothing here can change
     * that — iOS can dismiss its own sheet, Android cannot reach across to
     * Chrome's — so the server's completion page tells the person to go back to
     * FUTO Notes, and their return lands on the step the engine reports.
     * Whichever way they come back, the phase is already IDLE, so it is not
     * mistaken for a dismissal.
     */
    fun closeAndReturn() {
        if (phase == Phase.IDLE) return
        phase = Phase.IDLE
        onDismiss = null
        runCatching {
            activity.startActivity(
                Intent(activity, activity.javaClass).addFlags(
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP,
                ),
            )
        }
    }

    fun onAppPaused() {
        if (phase == Phase.LAUNCHED) phase = Phase.IN_BROWSER
    }

    /**
     * Coming back with a tab still open means the person dismissed it — unless
     * a sign-in redirect is waiting, which `MainActivity` delivered before this
     * resume: then the tab finished, and the wizard takes the redirect.
     */
    fun onAppResumed(redirectWaiting: Boolean = HostedSignInRedirects.pending != null) {
        if (phase != Phase.IN_BROWSER) return
        phase = Phase.IDLE
        val dismissed = onDismiss
        onDismiss = null
        if (!redirectWaiting) dismissed?.invoke()
    }
}
