package com.futo.notes.textfirst

import android.graphics.Bitmap
import android.graphics.Color
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The shared goldens (`tests/conformance/vault-image-references.json`, GH #65) through the
 * production loader on a real vault: a destination the engine does not call remote loads
 * exactly the golden file, or nothing. Each file is a picture of its own width, so the bitmap
 * says which file loaded.
 */
class VaultImageReferenceConformanceTest {
    @Test fun aNoteImageLoadsTheFileTheSharedGoldensSay() {
        val context = InstrumentationRegistry.getInstrumentation().context
        val target = InstrumentationRegistry.getInstrumentation().targetContext
        val fixture = JSONObject(
            context.assets.open("vault-image-references.json").bufferedReader().readText(),
        )
        val cases = fixture.getJSONArray("cases").let { array ->
            (0 until array.length()).map { array.getJSONObject(it) }
        }.filterNot { it.getString("reference").startsWith("http") }
        val vault = File(target.cacheDir, "vault-images-${UUID.randomUUID()}").apply { check(mkdirs()) }
        try {
            val files = cases.filterNot { it.isNull("file") }.map { it.getString("file") }.distinct()
            val widths = files.withIndex().associate { (index, file) -> file to 10 + index }
            for ((file, width) in widths) {
                val path = File(vault, file).apply { parentFile!!.mkdirs() }
                path.outputStream().use { out ->
                    Bitmap.createBitmap(width, 4, Bitmap.Config.ARGB_8888).apply {
                        eraseColor(Color.CYAN)
                        compress(Bitmap.CompressFormat.PNG, 100, out)
                        recycle()
                    }
                }
            }
            val loader = ImageLoader(target, vault)
            for (case in cases) {
                val reference = case.getString("reference")
                val expected = if (case.isNull("file")) null else widths.getValue(case.getString("file"))
                val loaded = CountDownLatch(1)
                var width: Int? = null
                loader.load(reference, remote = false, maxWidth = 1000) { bitmap ->
                    width = bitmap?.width
                    loaded.countDown()
                }
                assertTrue(reference, loaded.await(10, TimeUnit.SECONDS))
                assertEquals(reference, expected, width)
            }
        } finally {
            vault.deleteRecursively()
        }
    }
}
