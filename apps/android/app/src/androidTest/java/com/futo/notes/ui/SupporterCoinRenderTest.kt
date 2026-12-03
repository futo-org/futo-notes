package com.futo.notes.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SupporterCoinRenderTest {
    @get:Rule
    val composeTestRule = createComposeRule()

    /**
     * A device whose GL cannot run Filament gets the flat coin, and no attempt
     * is made to start the renderer.
     *
     * This is the path that used to be a crash rather than a fallback: Filament
     * aborts the process when a material fails to compile, so a licensed user on
     * such a device lost the whole app the moment Settings drew the coin. There
     * is no exception to catch, which is why the refusal has to happen before
     * Filament is handed a surface — and why this asserts the SURFACE is absent
     * and not merely that the glyph is present.
     */
    @Test
    fun aDeviceThatCannotRunFilamentGetsTheFlatCoin() {
        composeTestRule.setContent {
            Box(Modifier.testTag(TAG)) {
                SupporterCoin(diameter = 160.dp, glCanRunFilament = false)
            }
        }

        composeTestRule.onNodeWithTag(FLAT_COIN_TAG).assertExists()
        composeTestRule.onNodeWithTag(LIVE_COIN_TAG).assertDoesNotExist()
    }

    private companion object {
        const val TAG = "supporter-coin-under-test"
    }
}
