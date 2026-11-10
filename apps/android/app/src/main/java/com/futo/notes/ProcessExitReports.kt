package com.futo.notes

import android.app.ActivityManager
import android.app.ActivityManager.RunningAppProcessInfo
import android.app.ApplicationExitInfo
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import androidx.annotation.RequiresApi
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import org.json.JSONObject

/**
 * Process deaths Android recorded for this app (API 30+,
 * `ActivityManager.getHistoricalProcessExitReasons`) that no in-process handler
 * can see — a native crash, an ANR kill, a low-memory or excessive-resource kill
 * — written as pending crash reports into `<vault>/.crashlogs/`, where
 * [CrashReporter.loadPendingReports] scrubs and offers them like any other.
 *
 * Only a death this feature's process marked ([markProcess]) counts, which
 * leaves out older history and other processes, and only one the user could
 * see (foreground or visible). A Java crash (`REASON_CRASH`) is left to the
 * uncaught-exception handler; a plain `REASON_SIGNALED` SIGKILL proves nothing
 * (it is also how a low-memory kill reads on a device without
 * `isLowMemoryKillReportSupported`). The reason, status and importance are all
 * a report carries: never the system's description or a trace. API 28/29: no-op.
 */
object ProcessExitReports {
    private const val TAG = "ProcessExitReports"
    private const val MARKER_PREFIX = "futo-exit-v1"
    private const val MAX_STATE_SUMMARY_BYTES = 128

    /** The fields of one `ApplicationExitInfo` the import reads. */
    data class RecordedExit(
        val timestampMs: Long,
        val pid: Int,
        val processName: String,
        val reason: Int,
        val status: Int,
        val importance: Int,
        val processStateSummary: ByteArray?,
    )

    /** A pending crash report to write, under a name the same exit always gets. */
    class ExitReport(val fileName: String, val report: JSONObject)

    /** Stamp this process with its session id and app version, which Android
     *  hands back in the record of its death. Call once per process, early. */
    fun markProcess(context: Context, sessionId: String, version: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        runCatching {
            context.getSystemService(ActivityManager::class.java)
                .setProcessStateSummary(processMarker(sessionId, version))
        }
    }

    fun processMarker(sessionId: String, version: String): ByteArray =
        "$MARKER_PREFIX|$sessionId|$version".toByteArray(Charsets.UTF_8)
            .take(MAX_STATE_SUMMARY_BYTES)
            .toByteArray()

    /**
     * Import the recorded exits: write their reports ([writeNewReports]) and
     * keep the progress it returns, so a repeat scan, an Activity recreation, or
     * a report already sent or discarded never writes one again. A failure (the
     * binder call, a full disk) is logged and leaves the progress for the next
     * launch. Synchronized so two scans in one process cannot both read the old
     * progress. Binder call + disk — off-main.
     */
    @Synchronized
    fun importNewExits(context: Context, vaultRoot: File, prefs: SharedPreferences) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        try {
            val exits = context.getSystemService(ActivityManager::class.java)
                .getHistoricalProcessExitReasons(context.packageName, 0, 0)
                .map { it.toRecordedExit() }
            val importedThrough = prefs.getLong(Prefs.CRASH_EXITS_IMPORTED_THROUGH, 0L)
            val newest = writeNewReports(
                exits,
                importedThrough,
                File(vaultRoot, CrashReporter.CRASHLOGS_DIR),
                context.packageName,
                CrashReporter.deviceInfo,
            )
            if (newest > importedThrough) {
                prefs.edit().putLong(Prefs.CRASH_EXITS_IMPORTED_THROUGH, newest).apply()
            }
        } catch (e: Exception) {
            android.util.Log.w(TAG, "recorded process exits not imported", e)
        }
    }

    /** Write [exits]' reports ([reportsFor]) into [crashlogsDir] and return the
     *  newest exit seen — the progress to keep. Files first, so a write cut short
     *  rewrites the same names next time. A missing vault is never recreated:
     *  nothing is written and the progress stays at [importedThrough]. */
    fun writeNewReports(
        exits: List<RecordedExit>,
        importedThrough: Long,
        crashlogsDir: File,
        packageName: String,
        deviceInfo: String,
    ): Long {
        val reports = reportsFor(exits, importedThrough, packageName, deviceInfo)
        if (reports.isNotEmpty()) {
            if (!crashlogsDir.isDirectory && !crashlogsDir.mkdir()) return importedThrough
            reports.forEach { File(crashlogsDir, it.fileName).writeText(it.report.toString()) }
        }
        return maxOf(importedThrough, exits.maxOfOrNull { it.timestampMs } ?: importedThrough)
    }

    /** The reports [exits] yield — those after [importedThrough], in this app's
     *  marked main process, for a reportable reason, at user-visible importance. */
    fun reportsFor(
        exits: List<RecordedExit>,
        importedThrough: Long,
        packageName: String,
        deviceInfo: String,
    ): List<ExitReport> = exits.mapNotNull { exit ->
        if (exit.timestampMs <= importedThrough || exit.processName != packageName) return@mapNotNull null
        val reason = REPORTED_REASONS[exit.reason] ?: return@mapNotNull null
        if (exit.importance > RunningAppProcessInfo.IMPORTANCE_VISIBLE) return@mapNotNull null
        val marker = exit.processStateSummary?.toString(Charsets.UTF_8)?.split("|", limit = 3)
        if (marker?.size != 3 || marker[0] != MARKER_PREFIX) return@mapNotNull null
        val (_, sessionId, version) = marker
        val error = "Android ended the app: $reason (status ${exit.status}, importance ${exit.importance})"
        ExitReport(
            "crash-${exit.timestampMs}-exit-${exit.pid}.json",
            JSONObject().apply {
                put("type", "native_crash")
                put("exit_reason", reason)
                put("exit_status", exit.status)
                put("exit_importance", exit.importance)
                put("message", error)
                put("error", error)
                put("stack", "")
                put("timestamp", iso8601(exit.timestampMs))
                put("session_id", sessionId)
                put("platform", "android-native")
                put("version", version)
                put("app_version", version)
                put("device_info", deviceInfo)
            },
        )
    }

    private val REPORTED_REASONS = mapOf(
        ApplicationExitInfo.REASON_CRASH_NATIVE to "native crash",
        ApplicationExitInfo.REASON_ANR to "not responding (ANR)",
        ApplicationExitInfo.REASON_LOW_MEMORY to "low memory",
        ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE to "excessive resource use",
    )

    @RequiresApi(Build.VERSION_CODES.R)
    private fun ApplicationExitInfo.toRecordedExit() =
        RecordedExit(timestamp, pid, processName, reason, status, importance, processStateSummary)

    private fun iso8601(timestampMs: Long): String =
        SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.US)
            .apply { timeZone = TimeZone.getTimeZone("UTC") }
            .format(Date(timestampMs))
}
