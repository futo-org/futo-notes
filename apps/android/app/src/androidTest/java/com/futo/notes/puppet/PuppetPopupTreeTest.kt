package com.futo.notes.puppet

import android.view.Gravity
import android.view.View
import android.view.inspector.WindowInspector
import android.widget.Button
import android.widget.FrameLayout
import android.widget.PopupMenu
import android.widget.PopupWindow
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import com.futo.notes.textfirst.TextFirstToolbarTestActivity
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A platform popup has no Compose semantics, so `/tree` reads its views: the floating text
 * menu's buttons and a PopupMenu's rows are `menu` buttons a tap {text} can aim at
 * (pc_dbe743847ec6, pc_2fa7dc1cf2e4).
 */
class PuppetPopupTreeTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    private fun buttons(scenario: ActivityScenario<TextFirstToolbarTestActivity>): Map<String, String> {
        instrumentation.waitForIdleSync()
        var reply: PuppetReply? = null
        scenario.onActivity { activity ->
            reply = tree(activity.window.decorView, WindowInspector.getGlobalWindowViews(), null)
        }
        val nodes = JSONObject(reply!!.body).getJSONArray("nodes")
        return (0 until nodes.length()).map(nodes::getJSONObject)
            .filter { it.getString("role") == "button" }
            .associate { it.getString("text") to it.getString("section") }
    }

    private fun covered(scenario: ActivityScenario<TextFirstToolbarTestActivity>): Boolean {
        instrumentation.waitForIdleSync()
        var covered = false
        scenario.onActivity { activity ->
            covered = popupCovers(WindowInspector.getGlobalWindowViews(), activity.window.decorView, null)
        }
        return covered
    }

    private fun shownWhen(
        scenario: ActivityScenario<TextFirstToolbarTestActivity>,
        ready: (Map<String, String>) -> Boolean,
    ): Map<String, String> {
        val deadline = System.nanoTime() + 3_000_000_000L
        var shown = buttons(scenario)
        while (!ready(shown) && System.nanoTime() < deadline) {
            Thread.sleep(50)
            shown = buttons(scenario)
        }
        return shown
    }

    @Test fun aPopupWindowsButtonsAndAPopupMenusRowsAreMenuButtons() {
        ActivityScenario.launch(TextFirstToolbarTestActivity::class.java).use { scenario ->
            var popup: PopupWindow? = null
            var anchor: Button? = null
            scenario.onActivity { activity ->
                val root = FrameLayout(activity)
                anchor = Button(activity).apply { text = "anchor" }
                root.addView(anchor, FrameLayout.LayoutParams(300, 120, Gravity.TOP or Gravity.START).apply { topMargin = 300 })
                activity.setContentView(root)
                root.post {
                    popup = PopupWindow(Button(activity).apply { text = "Paste" }, 400, 150).apply {
                        showAtLocation(root, Gravity.TOP or Gravity.START, 40, 200)
                    }
                }
            }
            assertEquals("menu", shownWhen(scenario) { "Paste" in it }["Paste"])
            assertTrue("a popup with a button covers the screen", covered(scenario))

            // A text caret's handle is a popup with no button: a touch the app missed still reads as one.
            scenario.onActivity { activity ->
                popup?.dismiss()
                popup = PopupWindow(View(activity), 60, 60).apply {
                    showAtLocation(anchor, Gravity.TOP or Gravity.START, 40, 200)
                }
            }
            shownWhen(scenario) { "Paste" !in it }
            assertFalse("a popup with no button covers nothing", covered(scenario))

            var menu: PopupMenu? = null
            scenario.onActivity { activity ->
                popup?.dismiss()
                menu = PopupMenu(activity, anchor!!).apply {
                    this.menu.add("Add above")
                    this.menu.add("Delete row")
                    show()
                }
            }
            // A PopupMenu opens with an animation: its rows are placed once it ends.
            val shown = shownWhen(scenario) { "Add above" in it && "Delete row" in it }
            assertEquals("$shown", "menu", shown["Add above"])
            assertEquals("$shown", "menu", shown["Delete row"])
            scenario.onActivity { menu?.dismiss() }
        }
    }
}
