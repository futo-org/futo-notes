package com.futo.notes

import org.junit.Assert.fail
import org.junit.Test

/**
 * `direct` ships to GitLab, Obtainium and F-Droid with no Play services
 * (ADR 0007): the Play Billing Library, and anything of Google Play services,
 * must not be on its classpath at all. This test's classpath is the
 * `directDebug` variant's runtime classpath, so a dependency that leaked into
 * `direct` — a plain `implementation` where `playImplementation` was meant, or
 * a library that pulls billing in transitively — loads here and fails it.
 */
class DirectHasNoPlayBillingTest {
    @Test
    fun `direct carries no Play Billing or Play services classes`() {
        for (name in listOf(
            "com.android.billingclient.api.BillingClient",
            "com.google.android.gms.common.GoogleApiAvailability",
            "com.android.vending.billing.IInAppBillingService",
        )) {
            val loaded = runCatching { Class.forName(name, false, javaClass.classLoader) }.isSuccess
            if (loaded) fail("$name is on the direct flavor's classpath (ADR 0007)")
        }
    }
}
