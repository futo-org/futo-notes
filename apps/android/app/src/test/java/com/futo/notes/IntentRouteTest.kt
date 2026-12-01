package com.futo.notes

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Which handler a VIEW intent reaches. Before hosted sign-in, every VIEW intent
 * went to the license handler; a sign-in redirect must reach the wizard
 * instead, and only this build's own scheme may.
 */
class IntentRouteTest {
    private val view = "android.intent.action.VIEW"
    private val dev = "tech.futo.notes.dev"
    private val redirect = "tech.futo.notes.dev:/sign-in?code=c&state=s"
    private val back = "tech.futo.notes.dev:/return"

    /** Each build's return address is its own scheme on `/return`. */
    private fun routeOf(action: String?, data: String?, scheme: String) =
        intentRouteOf(action, data, scheme, "$scheme:/return")

    @Test
    fun `this build's sign-in redirect goes to the hosted wizard`() {
        assertEquals(IntentRoute.HostedSignIn(redirect), routeOf(view, redirect, dev))
    }

    @Test
    fun `a license link still goes to the license handler`() {
        val link = "futonotes://license/key/activation"
        assertEquals(IntentRoute.License(link), routeOf(view, link, dev))
    }

    @Test
    fun `the other build's redirect goes nowhere`() {
        assertEquals(
            IntentRoute.None,
            routeOf(view, "tech.futo.notes:/sign-in?code=c&state=s", dev),
        )
        assertEquals(
            IntentRoute.None,
            routeOf(view, redirect, "tech.futo.notes"),
        )
    }

    @Test
    fun `an account page handing the browser back is not a sign-in to complete`() {
        assertEquals(IntentRoute.None, routeOf(view, back, dev))
        assertEquals(IntentRoute.None, routeOf(view, "$back?state=s", dev))
    }

    @Test
    fun `a launch with no link goes nowhere`() {
        assertEquals(IntentRoute.None, routeOf("android.intent.action.MAIN", null, dev))
        assertEquals(IntentRoute.None, routeOf(view, null, dev))
    }
}
