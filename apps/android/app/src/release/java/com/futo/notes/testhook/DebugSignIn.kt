package com.futo.notes.testhook

/**
 * A release build cannot sign in as a test user. The working implementation
 * lives in the `debug` source set; this sibling at the same name keeps the
 * call site compiling while a release APK carries none of it.
 */
object DebugSignIn {
    const val AVAILABLE = false

    suspend fun redirect(start: String, sub: String): String =
        throw UnsupportedOperationException("test sign-in exists only in debug builds")
}
