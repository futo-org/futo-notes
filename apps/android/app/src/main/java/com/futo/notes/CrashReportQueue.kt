package com.futo.notes

import com.futo.notes.storage.prepareVaultDirectory
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.security.MessageDigest
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlinx.coroutines.CancellationException
import org.json.JSONArray
import org.json.JSONObject
import uniffi.futo_notes_ffi.NoteStore

internal inline fun promoteCrashReportsBestEffort(promote: () -> Unit): Unit {
    try {
        promote()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.w("CrashReporter", "Crash reports could not be promoted", e)
    }
}

internal class PendingCrashReport(val file: File, val report: JSONObject)

internal object CrashReportQueue {
    private val queueLock = ReentrantLock()
    private val pendingLock = Any()

    fun prepareVaultWithCrashQueue(noBackupFilesDir: File, vault: File, mayCreate: Boolean): Boolean =
        prepareVaultDirectory(vault, mayCreate) { settleVaultReports(noBackupFilesDir, vault) }

    fun settleVaultReports(
        noBackupFilesDir: File,
        vault: File,
        promote: (() -> Unit)? = null,
    ): Unit {
        try {
            if (promote != null) promoteCrashReportsBestEffort(promote)
        } finally {
            synchronized(pendingLock) {
                val pending = pendingDirectory(noBackupFilesDir, vault)
                if (!Files.notExists(pending.toPath(), NOFOLLOW_LINKS)) {
                    val reports = pending.listFiles { file -> file.name.endsWith(".json") }
                        ?: throw IOException("Pending crash reports could not be listed")
                    reports.forEach { raw -> Files.deleteIfExists(raw.toPath()) }
                }
            }
        }
    }

    fun promoteVaultReports(noBackupFilesDir: File, vault: File, store: NoteStore): Unit =
        promoteReports(noBackupFilesDir, vault, store::scrubCrashReportWithVaultListing)

    private fun queueRoot(noBackupFilesDir: File): File = File(noBackupFilesDir, "crashlogs")

    private fun deliveryDirectory(noBackupFilesDir: File): File =
        File(queueRoot(noBackupFilesDir), "delivery")

    private fun pendingRoot(noBackupFilesDir: File): File = File(queueRoot(noBackupFilesDir), "pending")

    fun pendingDirectory(noBackupFilesDir: File, vault: File): File {
        val digest = MessageDigest.getInstance("SHA-256").digest(vault.absolutePath.toByteArray())
        val vaultKey = digest.joinToString("") { "%02x".format(it) }
        return File(pendingRoot(noBackupFilesDir), vaultKey)
    }

    fun promoteReports(
        noBackupFilesDir: File,
        vault: File,
        scrubCrashReport: (filename: String, reportJson: String) -> String?,
    ): Unit {
        if (!queueLock.tryLock()) return
        try {
            synchronized(pendingLock) { promotePendingReports(noBackupFilesDir, vault, scrubCrashReport) }
        } finally {
            queueLock.unlock()
        }
    }

    private fun promotePendingReports(
        noBackupFilesDir: File,
        vault: File,
        scrubCrashReport: (filename: String, reportJson: String) -> String?,
    ): Unit {
        val pending = pendingDirectory(noBackupFilesDir, vault)
        val delivery = deliveryDirectory(noBackupFilesDir)
        for (raw in reportFiles(pending)) {
            val target = File(delivery, "${pending.name}-${raw.name}")
            if (target.isFile) {
                Files.deleteIfExists(raw.toPath())
                continue
            }
            val scrubbed = try {
                scrubCrashReport(raw.name, raw.readText()) ?: continue
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                continue
            }
            Files.createDirectories(delivery.toPath())
            val temp = Files.createTempFile(delivery.toPath(), "report-", ".tmp")
            try {
                temp.toFile().outputStream().use { output ->
                    output.write(scrubbed.toByteArray(Charsets.UTF_8))
                    output.fd.sync()
                }
                Files.move(temp, target.toPath(), ATOMIC_MOVE)
                Files.deleteIfExists(raw.toPath())
            } finally {
                Files.deleteIfExists(temp)
            }
        }
    }

    fun loadPendingReports(noBackupFilesDir: File): List<PendingCrashReport> = queueLock.withLock {
        reportFiles(deliveryDirectory(noBackupFilesDir))
            .sortedBy { it.name.substringAfter("crash-") }
            .mapNotNull { file ->
                // A process can die after promotion but before unlinking the raw file.
                val raw = File(pendingRoot(noBackupFilesDir), file.name.replaceFirst('-', '/'))
                runCatching {
                    Files.deleteIfExists(raw.toPath())
                    PendingCrashReport(file, JSONObject(file.readText()))
                }.getOrNull()
            }
    }

    fun clearPrivateReports(noBackupFilesDir: File): Unit = queueLock.withLock {
        synchronized(pendingLock) {
            val directory = queueRoot(noBackupFilesDir)
            if (!directory.exists()) return
            // The installed Rust hook needs the parent of its pending directory.
            val pending = pendingRoot(noBackupFilesDir)
            val queues = if (pending.exists()) pending.listFiles() else emptyArray()
            if (queues == null || queues.any { !it.deleteRecursively() } ||
                !deliveryDirectory(noBackupFilesDir).deleteRecursively()) {
                throw IOException("Private crash reports could not be removed")
            }
        }
    }

    fun discard(pending: List<PendingCrashReport>): Unit = queueLock.withLock {
        pending.forEach { it.file.delete() }
    }

    /** Sends the reports still queued from the dialog, with a per-report fallback. */
    fun sendPendingReports(
        pending: List<PendingCrashReport>,
        userNote: String?,
        post: (url: String, body: String) -> Boolean = ::postCrashReport,
    ): Pair<Int, Int> = queueLock.withLock {
        val queued = pending.filter { it.file.isFile }
        if (queued.isEmpty()) return 0 to 0
        val bodies = queued.map { JSONObject(it.report.toString()) }
        if (!userNote.isNullOrBlank()) {
            bodies.forEach {
                it.put("user_note", userNote)
                it.put("user_description", userNote)
            }
        }

        val batch = JSONObject().put("crashes", JSONArray(bodies))
        if (post("${CrashlogEndpoint.baseUrl}/api/crashes", batch.toString())) {
            discard(queued)
            return queued.size to 0
        }

        var sent = 0
        queued.zip(bodies).forEach { (report, body) ->
            if (post("${CrashlogEndpoint.baseUrl}/api/crash", body.toString())) {
                report.file.delete()
                sent++
            }
        }
        sent to (queued.size - sent)
    }

    private fun reportFiles(directory: File): List<File> =
        directory.listFiles { file ->
            file.name.endsWith(".json") && Files.isRegularFile(file.toPath(), NOFOLLOW_LINKS)
        }.orEmpty().toList()
}
