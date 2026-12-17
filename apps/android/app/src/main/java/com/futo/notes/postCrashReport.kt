package com.futo.notes

import java.net.HttpURLConnection
import java.net.URL

internal fun postCrashReport(url: String, body: String): Boolean = try {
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
    android.util.Log.e("CrashReporter", "crash upload failed", e)
    false
}
