package com.futo.notes.testhook

import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Walks a hosted sign-in the way a browser would, for a test user, with no
 * browser: Puppet cannot reach into a Custom Tab.
 *
 * Three hops, each a `302` read rather than followed: the API's
 * `/api/auth/oidc/start` to the provider's `/authorize`, the provider's no-UI
 * `/test/authorize?sub=` (the mock identity provider in the hosted test stack)
 * back to the API's callback, and the callback to this app's redirect — which
 * comes back as a string, the way [com.futo.notes.sync.hosted.HostedSignInRedirects]
 * would receive it. Cookies ride along in a private jar, because the API binds
 * the sign-in to the browser that started it. A plain name → value map rather
 * than `java.net.CookieManager`, which drops the API's path-scoped cookie on an
 * IP-literal host; every hop here is the test stack on one loopback address.
 *
 * Debug source set only. The release sibling at the same name refuses, so a
 * release APK carries none of this.
 */
object DebugSignIn {
    const val AVAILABLE = true

    suspend fun redirect(start: String, sub: String): String = withContext(Dispatchers.IO) {
        val jar = mutableMapOf<String, String>()
        val authorize = hop(jar, URI(start))
        val encoded = URLEncoder.encode(sub, "UTF-8")
        val separator = if (authorize.rawQuery.isNullOrEmpty()) "" else "&"
        val test = URI(
            "${authorize.scheme}://${authorize.rawAuthority}/test/authorize?" +
                "${authorize.rawQuery.orEmpty()}${separator}sub=$encoded" +
                "&email=$encoded%40example.test&name=$encoded",
        )
        val callback = hop(jar, test)
        hop(jar, callback).toString()
    }

    private fun hop(jar: MutableMap<String, String>, uri: URI): URI {
        val connection = URL(uri.toString()).openConnection() as HttpURLConnection
        try {
            connection.instanceFollowRedirects = false
            if (jar.isNotEmpty()) {
                connection.setRequestProperty("Cookie", jar.entries.joinToString("; ") { "${it.key}=${it.value}" })
            }
            val status = connection.responseCode
            connection.headerFields.entries
                .filter { it.key.equals("Set-Cookie", ignoreCase = true) }
                .flatMap { it.value }
                .map { it.substringBefore(';') }
                .filter { '=' in it }
                .forEach { jar[it.substringBefore('=').trim()] = it.substringAfter('=').trim() }
            val location = connection.getHeaderField("Location")
            if (status != 302 || location == null) {
                val body = (connection.errorStream ?: connection.inputStream)?.bufferedReader()?.readText()
                throw IllegalStateException("${uri.path} answered $status: $body")
            }
            return uri.resolve(location)
        } finally {
            connection.disconnect()
        }
    }
}
