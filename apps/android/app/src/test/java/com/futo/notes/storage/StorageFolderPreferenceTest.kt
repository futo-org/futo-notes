package com.futo.notes.storage

import android.content.SharedPreferences
import com.futo.notes.Prefs
import java.io.File
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StorageFolderPreferenceTest {
    private class PreferenceFile(private val writeSucceeds: Boolean) {
        val original = mapOf(
            Prefs.STORAGE_MODE to "DEVICE",
            Prefs.DEVICE_FOLDER to "/old",
            Prefs.SYNC_PASSWORD_IV to "iv",
            Prefs.SYNC_PASSWORD_CT to "ciphertext",
        )
        val cached = original.toMutableMap()
        val writes = mutableListOf<Map<String, String>>()

        private fun editor(): SharedPreferences.Editor {
            val updates = mutableMapOf<String, String?>()
            return Proxy.newProxyInstance(
                SharedPreferences.Editor::class.java.classLoader,
                arrayOf(SharedPreferences.Editor::class.java),
            ) { proxy, method, arguments ->
                when (method.name) {
                    "putString" -> proxy.also { updates[arguments[0] as String] = arguments[1] as String? }
                    "remove" -> proxy.also { updates[arguments[0] as String] = null }
                    "commit" -> {
                        updates.forEach { (key, value) ->
                            if (value == null) cached.remove(key) else cached[key] = value
                        }
                        writes.add(cached.toMap())
                        writeSucceeds
                    }
                    else -> error("Unexpected preferences editor call: ${method.name}")
                }
            } as SharedPreferences.Editor
        }

        val prefs = Proxy.newProxyInstance(
            SharedPreferences::class.java.classLoader,
            arrayOf(SharedPreferences::class.java),
        ) { _, method, arguments ->
            when (method.name) {
                "getString" -> cached[arguments[0] as String] ?: arguments[1]
                "edit" -> editor()
                else -> error("Unexpected preferences call: ${method.name}")
            }
        } as SharedPreferences
    }

    @Test
    fun theStorageChoiceAndPasswordRemovalShareOneCommit() {
        val file = PreferenceFile(writeSucceeds = true)

        assertTrue(NotesStorage.commitStorageFolderChoice(file.prefs, StorageMode.APP, null))
        assertEquals(listOf(mapOf(Prefs.STORAGE_MODE to "APP", Prefs.DEVICE_FOLDER to "/old")), file.writes)
    }

    @Test
    fun explicitlyPickingTheDefaultPathPersistsItAsChosen() {
        val file = PreferenceFile(writeSucceeds = true)
        val defaultFolder = File("/storage/emulated/0/Documents/FUTO Notes")

        assertTrue(NotesStorage.commitStorageFolderChoice(file.prefs, StorageMode.DEVICE, defaultFolder))
        assertEquals(defaultFolder.absolutePath, file.writes.single()[Prefs.DEVICE_FOLDER])

        assertTrue(NotesStorage.commitStorageFolderChoice(file.prefs, StorageMode.DEVICE, null))
        assertFalse(file.writes.last().containsKey(Prefs.DEVICE_FOLDER))
    }

    @Test
    fun failedDiskWritesRestoreTheCachedChoiceAndPassword() {
        val file = PreferenceFile(writeSucceeds = false)

        assertFalse(NotesStorage.commitStorageFolderChoice(file.prefs, StorageMode.APP, null))
        assertEquals(2, file.writes.size)
        assertEquals(file.original, file.writes.last())
        assertEquals(file.original, file.cached)
    }
}
