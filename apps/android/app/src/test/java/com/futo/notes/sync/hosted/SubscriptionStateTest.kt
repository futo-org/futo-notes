package com.futo.notes.sync.hosted

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * The subscription in words. The server's status becomes a sentence exactly
 * here, and a status nobody recognized must still say something true.
 */
class SubscriptionStateTest {
    /** Stands in for the relative-time renderer, so the wording is pinned. */
    private val relativeTime: (Long) -> String = { "in 4 days" }

    private fun status(
        status: String?,
        entitled: Boolean = true,
        graceUntil: String? = null,
    ) = billing(entitled = entitled, status = status, graceUntil = graceUntil)

    @Test
    fun `each status the server sends has its own wording`() {
        val cases = listOf(
            "active" to "sync.hosted.account.state.active",
            "expired" to "sync.hosted.account.state.expired",
            "revoked" to "sync.hosted.account.state.expired",
            null to "sync.hosted.account.state.none",
        )
        for ((status, path) in cases) {
            assertEquals(path, subscriptionStateMessage(status(status), relativeTime).path)
        }
    }

    @Test
    fun `a failed payment says when sync will pause`() {
        val message = subscriptionStateMessage(
            status("grace", graceUntil = "2026-09-22T00:00:00Z"),
            relativeTime,
        )
        assertEquals("sync.hosted.account.state.pastDue", message.path)
        assertEquals("in 4 days", message.arguments["when"])
    }

    @Test
    fun `fractional seconds in the grace date are still a date`() {
        val message = subscriptionStateMessage(
            status("on_hold", graceUntil = "2026-09-22T00:00:00.123Z"),
            relativeTime,
        )
        assertEquals("sync.hosted.account.state.pastDue", message.path)
    }

    @Test
    fun `a failed payment with no usable date still says payment failed`() {
        assertEquals(
            "sync.hosted.account.state.pastDueNoDate",
            subscriptionStateMessage(status("grace", graceUntil = null), relativeTime).path,
        )
        assertEquals(
            "sync.hosted.account.state.pastDueNoDate",
            subscriptionStateMessage(
                status("grace", graceUntil = "not a date"),
                relativeTime,
            ).path,
        )
    }

    @Test
    fun `a state nobody recognized falls back to the entitlement`() {
        assertEquals(
            "sync.hosted.account.state.active",
            subscriptionStateMessage(status("something_new", entitled = true), relativeTime).path,
        )
        assertEquals(
            "sync.hosted.account.state.none",
            subscriptionStateMessage(status("something_new", entitled = false), relativeTime).path,
        )
    }

    @Test
    fun `where it was bought is said, and nothing for an account that never subscribed`() {
        assertEquals(
            "sync.hosted.account.source.web",
            subscriptionSourceMessage(uniffi.futo_notes_ffi.BillingSource.WEB)?.path,
        )
        assertEquals(
            "sync.hosted.account.source.appStore",
            subscriptionSourceMessage(uniffi.futo_notes_ffi.BillingSource.APP_STORE)?.path,
        )
        assertEquals(
            "sync.hosted.account.source.play",
            subscriptionSourceMessage(uniffi.futo_notes_ffi.BillingSource.PLAY)?.path,
        )
        assertEquals(null, subscriptionSourceMessage(null))
    }
}
