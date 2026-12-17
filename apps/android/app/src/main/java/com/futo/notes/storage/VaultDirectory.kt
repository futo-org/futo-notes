package com.futo.notes.storage

import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS

internal fun prepareVaultDirectory(
    folder: File,
    mayCreate: Boolean,
    beforeCreate: () -> Unit = {},
): Boolean {
    return try {
        if (mayCreate && Files.notExists(folder.toPath(), NOFOLLOW_LINKS)) {
            beforeCreate()
            folder.mkdirs()
        }
        Files.newDirectoryStream(folder.toPath()).use { canCreateFiles(folder) }
    } catch (_: IOException) {
        false
    } catch (_: SecurityException) {
        false
    }
}

/** Creates and removes a hidden file: `File.canWrite` can be wrong under scoped storage. Only for
 *  a folder about to be used, which the other rules already allow (so never, in a dev build, the
 *  production notes folder, M3): a probe touches the folder, waking media scanners and sync apps. */
internal fun canCreateFiles(folder: File): Boolean {
    val probe = File(folder, ".futo-write-probe-${System.nanoTime()}")
    return try {
        probe.createNewFile().also { probe.delete() }
    } catch (_: IOException) {
        false
    } catch (_: SecurityException) {
        false
    }
}
