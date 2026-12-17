package com.futo.notes

import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class CrashReportQueueTest {
    @get:Rule val temp = TemporaryFolder()
    private val noBackupFilesDir: File get() = File(temp.root, "private").apply { mkdir() }
    private val vault: File get() = File(temp.root, "vault").apply { mkdir() }
    private val crashlogs: File get() = CrashReportQueue.pendingDirectory(noBackupFilesDir, vault).apply { mkdirs() }

    private val scrubCrashReport: (String, String) -> String? = { _, reportJson ->
        if (reportJson.contains("store-unavailable")) error("store unavailable")
        if (reportJson.trimStart().startsWith("{")) {
            reportJson.replace(vault.path, "<vault>").replace("/note/abc123", "/note/<note>")
        } else {
            null
        }
    }

    private fun plant(name: String, text: String) = File(crashlogs, name).apply { writeText(text) }

    private fun promoteAndLoad(): List<PendingCrashReport> {
        CrashReportQueue.promoteReports(noBackupFilesDir, vault, scrubCrashReport)
        return CrashReportQueue.loadPendingReports(noBackupFilesDir)
    }

    /** A report in the shape the app's own crash handler writes. */
    private fun report(error: String, route: String? = null) = JSONObject()
        .put("type", "native_crash")
        .put("message", error)
        .put("error", error)
        .put("stack", "at Foo.bar")
        .put("timestamp", "2026-12-10T00:00:00.000Z")
        .put("session_id", "s")
        .put("platform", "android-native")
        .put("version", "2.0.6")
        .apply { route?.let { put("route", it) } }
        .toString()

    @Test
    fun readPointReturnsScrubbedReportsAndSkipsWhatCannotBeScrubbedOrWhoseScrubThrows() {
        val scrubbable = plant(
            "crash-1.json",
            report("open failed: ${vault.path}/Private/diary.md", route = "/note/abc123"),
        )
        val notAnObject = plant("crash-2.json", "[1, 2]")
        val scrubThrows = plant("crash-3.json", report("store-unavailable"))

        val pending = promoteAndLoad()

        assertEquals(1, pending.size)
        assertFalse(scrubbable.exists())
        assertTrue(pending.single().file.isFile)
        assertEquals("open failed: <vault>/Private/diary.md", pending[0].report.getString("error"))
        assertEquals("/note/<note>", pending[0].report.getString("route"))
        assertTrue(notAnObject.exists())
        assertTrue(scrubThrows.exists())
    }

    @Test
    fun aReportWithoutASourceVaultListingStaysPendingOnlyUntilHandoff() {
        val source = vault
        val raw = plant("crash-1.json", report("failed to read private diary"))
        assertTrue(source.delete())

        CrashReportQueue.promoteReports(noBackupFilesDir, source) { _, _ -> null }

        assertTrue(raw.readText().contains("private diary"))
        CrashReportQueue.settleVaultReports(noBackupFilesDir, source) {
            CrashReportQueue.promoteReports(noBackupFilesDir, source) { _, _ -> null }
        }
        assertFalse(raw.exists())
        assertTrue(CrashReportQueue.loadPendingReports(noBackupFilesDir).isEmpty())
    }

    @Test
    fun sendPostsOnlyTheShownReportsWithTheNoteAsTypedAndDeletesOnlyWhatWasSent() {
        plant("crash-1.json", report("boom"))
        val skipped = plant("crash-2.json", "not json")
        plant("crash-3.json", report("lost"))
        val shown = promoteAndLoad()
        val posted = mutableListOf<Pair<String, JSONObject>>()

        // The batch endpoint fails, then "lost" fails on its own.
        val result = CrashReportQueue.sendPendingReports(shown, "I was typing") { url, body ->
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

    @Test
    fun aReportUploadedDuringCopyIsSentOnce() = runBlocking {
        plant("crash-1.json", report("boom"))
        val shown = promoteAndLoad()
        plant("crash-2.json", report("second"))
        val copyPromoting = CountDownLatch(1)
        val uploadStarted = CountDownLatch(1)
        val uploads = mutableListOf<String>()
        val upload: (String, String) -> Boolean = { _, body ->
            uploads += JSONObject(body).getJSONArray("crashes").getJSONObject(0).getString("error")
            true
        }

        val copy = async(Dispatchers.IO) {
            CrashReportQueue.promoteReports(noBackupFilesDir, vault) { filename, json ->
                copyPromoting.countDown()
                check(uploadStarted.await(5, TimeUnit.SECONDS))
                scrubCrashReport(filename, json)
            }
        }
        val sending = async(Dispatchers.IO) {
            check(copyPromoting.await(5, TimeUnit.SECONDS))
            uploadStarted.countDown()
            CrashReportQueue.sendPendingReports(shown, null, upload)
        }
        copy.await()
        assertEquals(1 to 0, sending.await())

        CrashReportQueue.sendPendingReports(shown, null, upload)
        CrashReportQueue.sendPendingReports(CrashReportQueue.loadPendingReports(noBackupFilesDir), null, upload)
        assertEquals(listOf("boom", "second"), uploads)
    }

    @Test
    fun recreatingAppStorageDiscardsOnlyThatVaultsRawReports() {
        plant("crash-1.json", report("already scrubbed"))
        val ready = promoteAndLoad().single()
        val oldRaw = plant("crash-2.json", report("old vault"))
        val otherVault = temp.newFolder("other")
        val otherQueue = CrashReportQueue.pendingDirectory(noBackupFilesDir, otherVault).apply { mkdirs() }
        val otherRaw = File(otherQueue, "crash-3.json").apply { writeText(report("other vault")) }
        val appVault = vault

        assertTrue(CrashReportQueue.prepareVaultWithCrashQueue(noBackupFilesDir, appVault, mayCreate = true))
        assertTrue(oldRaw.isFile)
        assertTrue(appVault.delete())
        assertTrue(CrashReportQueue.prepareVaultWithCrashQueue(noBackupFilesDir, appVault, mayCreate = true))
        assertTrue(appVault.isDirectory)

        assertFalse(oldRaw.exists())
        assertTrue(otherRaw.isFile)
        assertEquals(ready.file, promoteAndLoad().single().file)
    }

    @Test
    fun aBusyCopyDiscardsRawReportsBeforeTheNextLaunch(): Unit = runBlocking {
        plant("crash-1.json", report("already scrubbed"))
        val shown = promoteAndLoad()
        val raw = plant("crash-2.json", report("private pending report"))
        val appVault = File(temp.root, "app")
        val appQueue = CrashReportQueue.pendingDirectory(noBackupFilesDir, appVault).apply { mkdirs() }
        val appRaw = File(appQueue, "crash-3.json").apply { writeText(report("previous App vault")) }
        val posting = CountDownLatch(1)
        val release = CountDownLatch(1)
        val sending = async(Dispatchers.IO) {
            CrashReportQueue.sendPendingReports(shown, null) { _, _ ->
                posting.countDown()
                check(release.await(5, TimeUnit.SECONDS))
                true
            }
        }

        try {
            check(posting.await(5, TimeUnit.SECONDS))
            val promotion = async(Dispatchers.IO) {
                CrashReportQueue.settleVaultReports(noBackupFilesDir, vault) {
                    CrashReportQueue.promoteReports(noBackupFilesDir, vault, scrubCrashReport)
                }
                CrashReportQueue.settleVaultReports(noBackupFilesDir, appVault)
                check(appVault.mkdir())
            }
            withTimeout(1_000) { promotion.await() }
            assertFalse(raw.isFile)
            assertFalse(appRaw.isFile)
        } finally {
            release.countDown()
        }
        assertEquals(1 to 0, sending.await())
        for (root in listOf(vault, appVault)) {
            CrashReportQueue.promoteReports(noBackupFilesDir, root) { _, _ ->
                throw AssertionError("A discarded report was scrubbed on the next launch")
            }
        }
        assertTrue(CrashReportQueue.loadPendingReports(noBackupFilesDir).isEmpty())
    }

    @Test
    fun handoffMakesScrubbedReportsAvailableAfterTheSourceIsRemoved() {
        val raw = plant("crash-1.json", report("failed: ${vault.path}/Diary.md"))
        val skipped = plant("crash-2.json", "bad json")

        CrashReportQueue.settleVaultReports(noBackupFilesDir, vault) {
            CrashReportQueue.promoteReports(noBackupFilesDir, vault, scrubCrashReport)
        }

        assertFalse(raw.exists())
        assertFalse(skipped.exists())
        val vaultPath = vault.absolutePath
        assertTrue(vault.delete())
        val pending = CrashReportQueue.loadPendingReports(noBackupFilesDir)
        assertEquals("failed: <vault>/Diary.md", pending.single().report.getString("error"))
        assertFalse(pending.single().file.readText().contains(vaultPath))
        assertEquals(1 to 0, CrashReportQueue.sendPendingReports(pending, null) { _, _ -> true })
        assertFalse(pending.single().file.exists())
    }

    @Test
    fun anInterruptedPromotionRetiresTheRawCopyBeforeDelivery() {
        val pending = plant("crash-1.json", report("raw"))
        val shown = promoteAndLoad()
        pending.writeText(report("raw"))

        val reopened = CrashReportQueue.loadPendingReports(noBackupFilesDir)

        assertFalse(pending.exists())
        assertEquals(shown.single().file, reopened.single().file)
    }

    @Test
    fun onlyPrivateReportsAreLoadedSentOrDiscarded() {
        val adoptedLogs = File(vault, ".crashlogs").apply { mkdir() }
        val adopted = File(adoptedLogs, "crash-1.json").apply { writeText(report("adopted folder")) }
        plant("crash-1.json", report("send"))
        plant("crash-2.json", report("discard"))
        val otherVault = temp.newFolder("other-vault")
        val otherQueue = CrashReportQueue.pendingDirectory(noBackupFilesDir, otherVault).apply { mkdirs() }
        File(otherQueue, "crash-3.json").writeText(report("different vault"))
        val pending = promoteAndLoad()
        val posted = mutableListOf<JSONObject>()

        assertEquals(listOf("send", "discard"), pending.map { it.report.getString("error") })
        CrashReportQueue.sendPendingReports(pending.take(1), null) { _, body ->
            posted += JSONObject(body)
            true
        }
        CrashReportQueue.discard(pending.drop(1))

        assertEquals("send", posted.single().getJSONArray("crashes").getJSONObject(0).getString("error"))
        assertTrue(crashlogs.listFiles().orEmpty().isEmpty())
        assertTrue(File(otherQueue, "crash-3.json").isFile)
        assertEquals("adopted folder", JSONObject(adopted.readText()).getString("error"))
    }
}
