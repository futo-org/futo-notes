package com.futo.notes

import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID
import kotlinx.coroutines.CancellationException

/**
 * Native crash pipeline [app.md:61, settings.md:43] — the Android counterpart
 * of desktop `src/features/system/crashHandler.ts` + `src/features/system/crashReporter.ts`. An
 * uncaught-exception handler writes a JSON report into `<vault>/.crashlogs/`
 * on the way down (then chains to the platform handler, which kills the
 * process); the NEXT launch scans the folder — backgrounded, never gating
 * render — scrubs each report of user data ([loadPendingReports]), and either
 * auto-sends or shows the crash dialog (see MainActivityVault.initVault).
 */
object CrashReporter {
    private const val TAG = "CrashReporter"
    const val CRASHLOGS_DIR = ".crashlogs"

    /** Per-launch session id — mirrors the desktop `sessionId` UUID. */
    val sessionId: String = UUID.randomUUID().toString()

    val deviceInfo: String
        get() = "${Build.MANUFACTURER} ${Build.MODEL} | Android ${Build.VERSION.RELEASE}"

    @Volatile private var installed = false
    @Volatile private var installedVaultRoot: File? = null
    @Volatile private var installedVersion = ""

    /** Install the uncaught-exception handler. Chains to the previous handler
     *  (the platform default = rethrow semantics: Android still logs the crash
     *  and kills the process; we only persist a report on the way out).
     *  Install-once: onCreate runs again on Activity recreation in the same
     *  process, and re-chaining would make the handler chain to itself. */
    fun install(vaultRoot: File, version: String) {
        if (installed) return
        installed = true
        installedVaultRoot = vaultRoot
        installedVersion = version
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            runCatching { writeReport(vaultRoot, version, e) }
            previous?.uncaughtException(thread, e)
        }
    }

    /** Install the shared Rust panic hook (`installRustPanicReporter`) into the
     *  folder [install] chose; a no-op before [install]. Both the store's first
     *  core access and sync restoration install it off-main before their Rust
     *  work. PlatformTrust has already loaded the library at application startup. */
    fun installRustPanicHook() {
        val vaultRoot = installedVaultRoot ?: return
        uniffi.futo_notes_ffi.installRustPanicReporter(
            File(vaultRoot, CRASHLOGS_DIR).path,
            installedVersion,
            "android-native",
            deviceInfo,
            sessionId,
        )
    }

    private fun writeReport(vaultRoot: File, version: String, e: Throwable) {
        val dir = File(vaultRoot, CRASHLOGS_DIR).apply { mkdirs() }
        val ts = System.currentTimeMillis()
        val iso = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.US)
            .apply { timeZone = TimeZone.getTimeZone("UTC") }
            .format(Date(ts))
        val report = JSONObject().apply {
            put("type", "native_crash")
            put("message", e.toString())
            put("error", e.toString()) // desktop schema name (crashHandler.ts CrashReport.error)
            put("stack", e.stackTraceToString().take(8000))
            put("timestamp", iso)
            put("session_id", sessionId)
            put("platform", "android-native")
            put("version", version)
            put("app_version", version) // desktop schema name
            put("device_info", deviceInfo)
            put("os_version", Build.VERSION.RELEASE)
        }
        File(dir, "crash-$ts.json").writeText(report.toString())
    }

    /** A pending report scrubbed of user data, and the file it came from. */
    class PendingCrashReport(val file: File, val report: JSONObject)

    /**
     * THE read point for pending crash reports, oldest first: each one scrubbed
     * of user data by [scrubCrashReport] (the Rust rule, `NoteStore.scrubCrashReport`)
     * before anything can show or send it. A report that cannot be read, or
     * that the scrubber returns null for or fails on (the store is unavailable),
     * is skipped, and its file stays for a later launch. Disk I/O and a vault
     * walk per report — call off-main.
     */
    suspend fun loadPendingReports(
        vaultRoot: File,
        scrubCrashReport: suspend (String) -> String?,
    ): List<PendingCrashReport> =
        File(vaultRoot, CRASHLOGS_DIR)
            .listFiles { f -> f.name.endsWith(".json") }
            .orEmpty()
            .sortedBy { it.name }
            .mapNotNull { file ->
                try {
                    scrubCrashReport(file.readText())?.let { PendingCrashReport(file, JSONObject(it)) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    null
                }
            }

    /** Delete the reports the dialog showed (user chose "Don't Send"). Off-main. */
    fun discard(pending: List<PendingCrashReport>) {
        pending.forEach { it.file.delete() }
    }

    /**
     * Send exactly [pending] — what [loadPendingReports] returned and the dialog
     * showed — with the user's note added as typed: batch endpoint first,
     * falling back to per-report sends, the strategy of desktop
     * `sendPendingReports`. Sent reports' files are deleted; failures stay on
     * disk for the next launch. Returns (sent, failed). Network — call off-main.
     */
    fun sendPendingReports(
        pending: List<PendingCrashReport>,
        userNote: String?,
        post: (url: String, body: String) -> Boolean = ::post,
    ): Pair<Int, Int> {
        if (pending.isEmpty()) return 0 to 0
        val bodies = pending.map { JSONObject(it.report.toString()) }
        if (!userNote.isNullOrBlank()) {
            bodies.forEach {
                it.put("user_note", userNote)
                it.put("user_description", userNote) // desktop payload name
            }
        }

        val batch = JSONObject().put("crashes", JSONArray(bodies))
        if (post("${CrashlogEndpoint.baseUrl}/api/crashes", batch.toString())) {
            pending.forEach { it.file.delete() }
            return pending.size to 0
        }

        var sent = 0
        var failed = 0
        pending.zip(bodies).forEach { (report, body) ->
            if (post("${CrashlogEndpoint.baseUrl}/api/crash", body.toString())) {
                report.file.delete()
                sent++
            } else {
                failed++
            }
        }
        return sent to failed
    }

    private fun post(url: String, body: String): Boolean = try {
        val conn = URL(url).openConnection() as HttpURLConnection
        try {
            conn.requestMethod = "POST"
            conn.setRequestProperty("Content-Type", "application/json")
            conn.connectTimeout = 10_000
            conn.readTimeout = 10_000
            conn.doOutput = true
            conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            conn.responseCode in 200..299
        } finally {
            conn.disconnect()
        }
    } catch (e: Exception) {
        android.util.Log.e(TAG, "crash upload failed", e)
        false
    }
}
