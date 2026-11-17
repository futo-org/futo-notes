package com.futo.notes

import org.junit.Assert.assertNotNull
import org.junit.Test

/**
 * The control for `DirectHasNoPlayBillingTest`: the same lookup finds Play
 * Billing on the `play` flavor's classpath, so the `direct` lock fails for a
 * leaked dependency rather than passing for a lookup that never could succeed.
 */
class PlayCarriesPlayBillingTest {
    @Test
    fun `play carries Play Billing`() {
        assertNotNull(Class.forName("com.android.billingclient.api.BillingClient", false, javaClass.classLoader))
    }
}
