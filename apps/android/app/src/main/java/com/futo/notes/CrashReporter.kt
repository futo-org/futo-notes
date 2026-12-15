package com.futo.notes

import android.os.Build
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID

object CrashReporter {
    /** Per-launch session id — mirrors the desktop `sessionId` UUID. */
    val sessionId: String = UUID.randomUUID().toString()

    val deviceInfo: String
        get() = "${Build.MANUFACTURER} ${Build.MODEL} | Android ${Build.VERSION.RELEASE}"

    private data class CrashHandlerInstall(val directory: File, val version: String, val vaultPath: String)

    @Volatile private var installed: CrashHandlerInstall? = null

    internal fun requiresRestartForVault(vault: File): Boolean =
        installed?.vaultPath?.let { it != vault.absolutePath } == true

    /** Install the uncaught-exception handler. Chains to the previous handler
     *  (the platform default = rethrow semantics: Android still logs the crash
     *  and kills the process; we only persist a report on the way out).
     *  Install-once: onCreate runs again on Activity recreation in the same
     *  process, and re-chaining would make the handler chain to itself. */
    @Synchronized
    fun install(noBackupFilesDir: File, vault: File, version: String): Unit {
        if (installed != null) return
        val directory = CrashReportQueue.pendingDirectory(noBackupFilesDir, vault)
        installed = CrashHandlerInstall(directory, version, vault.absolutePath)
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            runCatching { writeReport(directory, version, e) }
            previous?.uncaughtException(thread, e)
        }
    }

    /** Install the shared Rust panic hook (`installRustPanicReporter`) into the
     *  folder [install] chose; a no-op before [install]. Both the store's first
     *  core access and sync restoration install it off-main before their Rust
     *  work. PlatformTrust has already loaded the library at application startup. */
    fun installRustPanicHook(): Unit {
        val handler = installed ?: return
        handler.directory.parentFile?.mkdirs()
        uniffi.futo_notes_ffi.installRustPanicReporter(
            handler.directory.path,
            handler.version,
            "android-native",
            deviceInfo,
            sessionId,
        )
    }

    private fun writeReport(directory: File, version: String, e: Throwable): Unit {
        directory.mkdirs()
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
        File(directory, "crash-$ts.json").writeText(report.toString())
    }
}
