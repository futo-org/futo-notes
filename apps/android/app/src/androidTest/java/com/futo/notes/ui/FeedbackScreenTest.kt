package com.futo.notes.ui

import android.app.Activity
import android.app.Application
import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.futo.notes.ImagePicker
import com.futo.notes.Prefs
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.ui.theme.FutoNotesTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The "doesn't look right" email error is about the address the user sent, so
 * it goes as soon as they edit that address, rather than staying under a
 * corrected one until the next Send.
 */
@RunWith(AndroidJUnit4::class)
class FeedbackScreenTest {
    @get:Rule
    val compose = createEmptyComposeRule()

    private val localization = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")

    @Test
    fun editingTheEmailClearsItsError() = showFeedbackScreen {
        val email = compose.onNode(hasSetTextAction() and hasText(text("feedback.emailLabel")))
        compose.onNode(hasSetTextAction() and hasText(text("feedback.messageLabel")))
            .performTextReplacement("Search results look wrong")
        email.performTextReplacement("foo")
        compose.onNodeWithText(text("common.actions.send")).performClick()
        compose.onNodeWithText(text("feedback.emailInvalid")).assertExists()

        email.performTextReplacement("reader@example.org")
        compose.onNodeWithText(text("feedback.emailInvalid")).assertDoesNotExist()
    }

    private fun text(key: String) = localization.localizedText(key)

    /** The picker registers for activity results, so it is built while its activity is created. */
    private fun showFeedbackScreen(test: () -> Unit) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        context.getSharedPreferences(Prefs.FILE, Context.MODE_PRIVATE).edit()
            .remove(Prefs.FEEDBACK_DRAFT).remove(Prefs.FEEDBACK_EMAIL).commit()
        val app = context.applicationContext as Application
        lateinit var picker: ImagePicker
        val callbacks = object : Application.ActivityLifecycleCallbacks {
            override fun onActivityPostCreated(activity: Activity, savedInstanceState: Bundle?) {
                if (activity.javaClass == ComponentActivity::class.java) {
                    picker = ImagePicker(activity as ComponentActivity) { localization }
                }
            }
            override fun onActivityCreated(a: Activity, state: Bundle?) = Unit
            override fun onActivityStarted(a: Activity) = Unit
            override fun onActivityResumed(a: Activity) = Unit
            override fun onActivityPaused(a: Activity) = Unit
            override fun onActivityStopped(a: Activity) = Unit
            override fun onActivitySaveInstanceState(a: Activity, state: Bundle) = Unit
            override fun onActivityDestroyed(a: Activity) = Unit
        }
        app.registerActivityLifecycleCallbacks(callbacks)
        try {
            ActivityScenario.launch(ComponentActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    activity.setContent {
                        FutoNotesTheme(darkTheme = false) {
                            CompositionLocalProvider(LocalLocalization provides localization) {
                                FeedbackScreen(picker, onBack = {}, onSent = {})
                            }
                        }
                    }
                }
                test()
            }
        } finally {
            app.unregisterActivityLifecycleCallbacks(callbacks)
        }
    }
}
