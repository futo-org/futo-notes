package com.futo.notes.textfirst

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.ParcelFileDescriptor
import android.view.inputmethod.EditorInfo
import androidx.core.content.ContextCompat
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue

/**
 * The system keyboard for one device test, reaching the app as a real keyboard does: every character goes through the
 * connection the system bound to the focused field, one per turn of the keyboard's main loop, so a connection the app
 * restarts under it drops what it sends, as Gboard's did (logcat: `commitText on inactive InputConnection`). Calling
 * the field's connection directly, as most tests do, cannot see that. [TestKeyboardService] runs in the test APK's own
 * process and is driven by broadcast; [use] makes it the keyboard and restores the one that was set.
 */
internal class TestKeyboard private constructor() {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    /**
     * Types [text] once the field the keyboard is bound to has [imeAction] (a cell's field is [EditorInfo.IME_ACTION_NONE]),
     * `\t` and `\n` as the Tab and Enter keys; returns once every character has been sent.
     */
    fun type(text: String, imeAction: Int) {
        val app = instrumentation.targetContext
        val sent = AtomicInteger(-1)
        val done = CountDownLatch(1)
        val reply = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                sent.set(intent.getIntExtra(TestKeyboardService.EXTRA_SENT, -1))
                done.countDown()
            }
        }
        ContextCompat.registerReceiver(app, reply, IntentFilter(TestKeyboardService.ACTION_TYPED), ContextCompat.RECEIVER_EXPORTED)
        try {
            app.sendBroadcast(Intent(TestKeyboardService.ACTION_TYPE).setPackage(instrumentation.context.packageName)
                .putExtra(TestKeyboardService.EXTRA_TEXT, text)
                .putExtra(TestKeyboardService.EXTRA_ACTION, imeAction)
                .putExtra(TestKeyboardService.EXTRA_REPLY_TO, app.packageName))
            assertTrue("the test keyboard never answered", done.await(30, TimeUnit.SECONDS))
            assertEquals("the test keyboard was never bound to a field with action $imeAction", text.length, sent.get())
        } finally { app.unregisterReceiver(reply) }
    }

    companion object {
        fun <T> use(block: (TestKeyboard) -> T): T {
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            val id = "${instrumentation.context.packageName}/${TestKeyboardService::class.java.name}"
            val previous = shell("settings get secure default_input_method").trim()
            shell("ime enable $id")
            shell("ime set $id")
            try {
                return block(TestKeyboard())
            } finally {
                if (previous.isNotEmpty() && previous != "null") shell("ime set $previous")
                shell("ime disable $id")
            }
        }

        private fun shell(command: String): String =
            ParcelFileDescriptor.AutoCloseInputStream(InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command))
                .use { it.readBytes().decodeToString() }
    }
}
