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

    @Test
    fun `this build's sign-in redirect goes to the hosted wizard`() {
        assertEquals(IntentRoute.HostedSignIn(redirect), intentRouteOf(view, redirect, dev))
    }

    @Test
    fun `a license link still goes to the license handler`() {
        val link = "futonotes://license/key/activation"
        assertEquals(IntentRoute.License(link), intentRouteOf(view, link, dev))
    }

    @Test
    fun `the other build's redirect goes nowhere`() {
        assertEquals(
            IntentRoute.None,
            intentRouteOf(view, "tech.futo.notes:/sign-in?code=c&state=s", dev),
        )
        assertEquals(
            IntentRoute.None,
            intentRouteOf(view, redirect, "tech.futo.notes"),
        )
    }

    @Test
    fun `a launch with no link goes nowhere`() {
        assertEquals(IntentRoute.None, intentRouteOf("android.intent.action.MAIN", null, dev))
        assertEquals(IntentRoute.None, intentRouteOf(view, null, dev))
    }
}
