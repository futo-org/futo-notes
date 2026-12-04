package com.futo.notes

import android.os.Build
import java.net.HttpURLConnection
import java.net.URL
import java.util.Base64
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

object FeedbackSubmission {
    const val MAX_MESSAGE_LENGTH = 10_000

    // The crashlog server's rule, copied in each shell (drift-registry
    // `feedback-email-pattern`) so Send never meets a 400 for the address.
    private val EMAIL_PATTERN = Regex("""[^\s@]+@[^\s@]+\.[^\s@]+""")
    private const val MAX_EMAIL_LENGTH = 254

    private const val TAG = "FeedbackSubmission"

    fun isValidEmail(email: String): Boolean =
        email.length <= MAX_EMAIL_LENGTH && EMAIL_PATTERN.matches(email)

    private val feedbackApiUrl get() = "${CrashlogEndpoint.baseUrl}/api/feedback"

    fun body(message: String, images: List<ByteArray>, email: String? = null): JSONObject =
        JSONObject().apply {
            put("message", message)
            if (email != null) put("email", email)
            put("app_version", BuildConfig.VERSION_NAME)
            put("platform", "android")
            put("os_version", "Android ${Build.VERSION.RELEASE}")
            put("device_info", "${Build.MANUFACTURER} ${Build.MODEL}")
            put(
                "images",
                JSONArray().apply {
                    for (bytes in images) {
                        put(JSONObject().put("data", Base64.getEncoder().encodeToString(bytes)))
                    }
                },
            )
        }

    suspend fun send(message: String, email: String?, images: List<ByteArray>): Boolean =
        withContext(Dispatchers.IO) {
            try {
                val conn = URL(feedbackApiUrl).openConnection() as HttpURLConnection
                try {
                    conn.requestMethod = "POST"
                    conn.setRequestProperty("Content-Type", "application/json")
                    conn.connectTimeout = 10_000
                    conn.readTimeout = 30_000
                    conn.doOutput = true
                    conn.outputStream.use {
                        it.write(body(message, images, email).toString().toByteArray(Charsets.UTF_8))
                    }
                    conn.responseCode in 200..299
                } finally {
                    conn.disconnect()
                }
            } catch (e: Exception) {
                android.util.Log.e(TAG, "feedback upload failed", e)
                false
            }
        }
}
