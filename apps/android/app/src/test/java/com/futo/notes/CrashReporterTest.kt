package com.futo.notes

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The pending-report read point and send path. JVM tests cannot load the
 * Android FFI library, so the Rust scrubber is a stand-in here; the real
 * scrubber's output on Android is checked on the emulator.
 */
class CrashReporterTest {
    private val vault: File = Files.createTempDirectory("crash-reporter-test").toFile()
    private val crashlogs = File(vault, ".crashlogs").apply { mkdirs() }

    // Stand-in for NoteStore.scrubCrashReport: null for a non-object, as Rust
    // does, and a throw for the store being unavailable.
    private val scrubCrashReport: suspend (String) -> String? = { reportJson ->
        if (reportJson.contains("store-unavailable")) error("store unavailable")
        if (reportJson.trimStart().startsWith("{")) {
            reportJson.replace(vault.path, "<vault>").replace("/note/abc123", "/note/<note>")
        } else {
            null
        }
    }

    private fun plant(name: String, text: String) = File(crashlogs, name).apply { writeText(text) }

    @Test
    fun readPointReturnsScrubbedReportsAndSkipsWhatCannotBeScrubbedOrWhoseScrubThrows() {
        val scrubbable = plant(
            "crash-1.json",
            JSONObject()
                .put("error", "open failed: ${vault.path}/Private/diary.md")
                .put("route", "/note/abc123")
                .toString(),
        )
        val notAnObject = plant("crash-2.json", "[1, 2]")
        val scrubThrows = plant("crash-3.json", """{"error":"store-unavailable"}""")

        val pending = runBlocking { CrashReporter.loadPendingReports(vault, scrubCrashReport) }

        assertEquals(listOf(scrubbable), pending.map { it.file })
        assertEquals("open failed: <vault>/Private/diary.md", pending[0].report.getString("error"))
        assertEquals("/note/<note>", pending[0].report.getString("route"))
        assertTrue(notAnObject.exists())
        assertTrue(scrubThrows.exists())
    }

    @Test
    fun sendPostsOnlyTheShownReportsWithTheNoteAsTypedAndDeletesOnlyWhatWasSent() {
        plant("crash-1.json", """{"error":"boom"}""")
        val skipped = plant("crash-2.json", "not json")
        plant("crash-3.json", """{"error":"lost"}""")
        val shown = runBlocking { CrashReporter.loadPendingReports(vault, scrubCrashReport) }
        val posted = mutableListOf<Pair<String, JSONObject>>()

        // The batch endpoint fails, then "lost" fails on its own.
        val result = CrashReporter.sendPendingReports(shown, "I was typing") { url, body ->
            posted += url to JSONObject(body)
            url.endsWith("/api/crash") && !body.contains("lost")
        }

        assertEquals(1 to 1, result)
        val (batchUrl, batch) = posted.first()
        assertTrue(batchUrl.endsWith("/api/crashes"))
        assertEquals(2, batch.getJSONArray("crashes").length())
        val singles = posted.drop(1)
        assertEquals(listOf("boom", "lost"), singles.map { it.second.getString("error") })
        singles.forEach { assertEquals("I was typing", it.second.getString("user_description")) }
        assertFalse(shown[0].file.exists())
        assertTrue(shown[1].file.exists())
        assertTrue(skipped.exists())
    }
}
