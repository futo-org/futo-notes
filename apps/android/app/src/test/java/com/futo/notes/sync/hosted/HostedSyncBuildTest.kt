package com.futo.notes.sync.hosted

import com.futo.notes.BuildConfig
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.futo_notes_ffi.HostedDistribution

/**
 * Each flavor tells Rust's purchase rule where it ships from: `play` sells
 * only through Play, `direct` may link to the web (ADR 0005, 0007). Run under
 * both flavors by `just test-android-native`, which is what locks both.
 */
class HostedSyncBuildTest {
    @Test
    fun `the flavor reports its own distribution to the purchase rule`() {
        val expected =
            if (BuildConfig.IS_PLAY_BUILD) HostedDistribution.ANDROID_PLAY else HostedDistribution.ANDROID_DIRECT
        assertEquals(expected, HostedSyncBuild.distribution)
    }
}
