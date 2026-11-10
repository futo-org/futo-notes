package com.futo.notes

import android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_CACHED
import android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
import android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_VISIBLE
import android.app.ApplicationExitInfo
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which recorded process deaths become crash reports, and what they carry. */
class ProcessExitReportsTest {
    private val packageName = "com.futo.notes.dev"
    private val marker = ProcessExitReports.processMarker("session-1", "1.4.0")

    private fun exit(
        reason: Int,
        timestampMs: Long = 2_000L,
        importance: Int = IMPORTANCE_FOREGROUND,
        processName: String = packageName,
        summary: ByteArray? = marker,
        pid: Int = 4242,
    ) = ProcessExitReports.RecordedExit(timestampMs, pid, processName, reason, 11, importance, summary)

    private fun reports(vararg exits: ProcessExitReports.RecordedExit, importedThrough: Long = 1_000L) =
        ProcessExitReports.reportsFor(exits.toList(), importedThrough, packageName, "Pixel | Android 16")

    @Test
    fun aVisibleNativeCrashAnrOrResourceKillIsReportedWithTheDyingProcessIdentity() {
        val found = reports(
            exit(ApplicationExitInfo.REASON_CRASH_NATIVE, timestampMs = 1_700_000_000_123L),
            exit(ApplicationExitInfo.REASON_ANR, timestampMs = 3_000L, importance = IMPORTANCE_VISIBLE),
            exit(ApplicationExitInfo.REASON_LOW_MEMORY, timestampMs = 4_000L),
            exit(ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE, timestampMs = 5_000L),
        )

        assertEquals(
            listOf("native crash", "not responding (ANR)", "low memory", "excessive resource use"),
            found.map { it.report.getString("exit_reason") },
        )
        val crash = found.first()
        assertEquals("crash-1700000000123-exit-4242.json", crash.fileName)
        assertEquals("native_crash", crash.report.getString("type"))
        assertEquals("Android ended the app: native crash (status 11, importance 100)", crash.report.getString("error"))
        assertEquals("", crash.report.getString("stack"))
        assertEquals("2023-11-14T22:13:20.123Z", crash.report.getString("timestamp"))
        assertEquals("session-1", crash.report.getString("session_id"))
        assertEquals("1.4.0", crash.report.getString("app_version"))
        assertEquals("android-native", crash.report.getString("platform"))
        assertEquals(
            setOf(
                "type", "exit_reason", "exit_status", "exit_importance", "message", "error", "stack",
                "timestamp", "session_id", "platform", "version", "app_version", "device_info",
            ),
            crash.report.keys().asSequence().toSet(),
        )
    }

    @Test
    fun routineEndingsJavaCrashesAndBareSignalsAreNotReported() {
        val routine = listOf(
            ApplicationExitInfo.REASON_EXIT_SELF,
            ApplicationExitInfo.REASON_USER_REQUESTED,
            ApplicationExitInfo.REASON_PACKAGE_UPDATED,
            ApplicationExitInfo.REASON_OTHER,
            ApplicationExitInfo.REASON_UNKNOWN,
            // The uncaught-exception handler reports a Java crash itself.
            ApplicationExitInfo.REASON_CRASH,
            // SIGKILL alone does not say low memory.
            ApplicationExitInfo.REASON_SIGNALED,
        )
        assertTrue(reports(*routine.map { exit(it) }.toTypedArray()).isEmpty())
    }

    @Test
    fun aBackgroundDeathAnotherProcessOrAnUnmarkedProcessIsNotReported() {
        assertTrue(
            reports(
                exit(ApplicationExitInfo.REASON_LOW_MEMORY, importance = IMPORTANCE_CACHED),
                exit(ApplicationExitInfo.REASON_CRASH_NATIVE, importance = IMPORTANCE_CACHED),
                exit(ApplicationExitInfo.REASON_CRASH_NATIVE, processName = "$packageName:remote"),
                // Before this feature: no marker.
                exit(ApplicationExitInfo.REASON_ANR, summary = null),
                exit(ApplicationExitInfo.REASON_ANR, summary = "something else".toByteArray()),
            ).isEmpty(),
        )
    }

    @Test
    fun anExitAlreadyImportedIsNotReportedAgain() {
        val crash = exit(ApplicationExitInfo.REASON_CRASH_NATIVE, timestampMs = 2_000L)
        assertEquals(1, reports(crash, importedThrough = 1_999L).size)
        assertTrue(reports(crash, importedThrough = 2_000L).isEmpty())
    }

    @Test
    fun theProcessMarkerFitsTheStateSummaryLimitAndKeepsAVersionWithBars() {
        assertTrue(ProcessExitReports.processMarker("s".repeat(36), "v".repeat(200)).size <= 128)
        val version = ProcessExitReports.processMarker("session-1", "1.4|beta")
        val found = reports(exit(ApplicationExitInfo.REASON_CRASH_NATIVE, summary = version))
        assertEquals("1.4|beta", found.single().report.getString("app_version"))
        assertFalse(found.single().report.has("description"))
    }

    @Test
    fun anImportedReportLoadsAndOnceDiscardedIsNeverWrittenAgain() = runBlocking<Unit> {
        val vault = Files.createTempDirectory("process-exit-test").toFile()
        val crashlogs = File(vault, CrashReporter.CRASHLOGS_DIR)
        val exits = listOf(
            exit(ApplicationExitInfo.REASON_CRASH_NATIVE, timestampMs = 2_000L),
            exit(ApplicationExitInfo.REASON_USER_REQUESTED, timestampMs = 3_000L),
        )

        val progress = ProcessExitReports.writeNewReports(exits, 1_000L, crashlogs, packageName, "Pixel")
        assertEquals("the newest exit seen, reported or not", 3_000L, progress)
        val pending = CrashReporter.loadPendingReports(vault) { it }
        assertEquals(listOf("crash-2000-exit-4242.json"), pending.map { it.file.name })
        assertEquals("native crash", pending.single().report.getString("exit_reason"))

        CrashReporter.discard(pending)
        assertEquals(progress, ProcessExitReports.writeNewReports(exits, progress, crashlogs, packageName, "Pixel"))
        assertTrue(crashlogs.listFiles().orEmpty().isEmpty())
        vault.deleteRecursively()
    }

    @Test
    fun aMissingVaultIsNotRecreatedAndKeepsTheExitForLater() {
        val parent = Files.createTempDirectory("process-exit-missing").toFile()
        val vault = File(parent, "vault")
        val progress = ProcessExitReports.writeNewReports(
            listOf(exit(ApplicationExitInfo.REASON_CRASH_NATIVE)),
            1_000L,
            File(vault, CrashReporter.CRASHLOGS_DIR),
            packageName,
            "Pixel",
        )
        assertEquals(1_000L, progress)
        assertFalse(vault.exists())
        parent.deleteRecursively()
    }
}
