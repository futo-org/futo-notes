package com.futo.notes.sync.hosted

import com.futo.notes.localization.LocalizedMessage
import java.time.Instant
import java.time.format.DateTimeParseException
import uniffi.futo_notes_ffi.BillingSource
import uniffi.futo_notes_ffi.BillingStatus

/**
 * The subscription, in words.
 *
 * `status` is the server's word for the subscription that entitles the account
 * (`active`, `grace`, `on_hold`, `expired`, `revoked`), carried through Rust
 * verbatim, so this is where it becomes a sentence a person reads. An
 * unrecognized status falls back to the entitlement — the one field that is
 * always meaningful — rather than showing the raw word.
 *
 * An account in a store's billing grace period says when sync stops, because
 * that is the only part of this a person can still act on. [relativeTime] is a parameter because
 * that date is rendered relative to now — and because taking the one function
 * this needs, rather than the whole `Localization`, is what lets a JVM unit test
 * read the wording without an Android runtime under it.
 *
 * A hand-written mirror of `src/features/sync/subscriptionState.ts` and
 * `apps/ios/Sources/Sync/Hosted/SubscriptionState.swift`, registered in
 * `scripts/drift-registry.json`.
 */
fun subscriptionStateMessage(
    billing: BillingStatus,
    relativeTime: (Long) -> String,
): LocalizedMessage = when (billing.status) {
    "active" -> LocalizedMessage("sync.hosted.account.state.active")
    "grace", "on_hold" -> pastDueMessage(billing.graceUntil, relativeTime)
    "expired", "revoked" -> LocalizedMessage("sync.hosted.account.state.expired")
    null -> LocalizedMessage("sync.hosted.account.state.none")
    else ->
        if (billing.entitled) {
            LocalizedMessage("sync.hosted.account.state.active")
        } else {
            LocalizedMessage("sync.hosted.account.state.none")
        }
}

/**
 * Where the subscription was bought, which is also where it is managed; null
 * for an account that never subscribed. The twin of `subscriptionSourceMessage`
 * in `src/features/sync/subscriptionState.ts` and iOS `SubscriptionState.swift`.
 */
fun subscriptionSourceMessage(source: BillingSource?): LocalizedMessage? = when (source) {
    BillingSource.WEB -> LocalizedMessage("sync.hosted.account.source.web")
    BillingSource.APP_STORE -> LocalizedMessage("sync.hosted.account.source.appStore")
    BillingSource.PLAY -> LocalizedMessage("sync.hosted.account.source.play")
    null -> null
}

private fun pastDueMessage(
    graceUntil: String?,
    relativeTime: (Long) -> String,
): LocalizedMessage {
    val millis = graceUntil?.let(::timestampMillis)
        ?: return LocalizedMessage("sync.hosted.account.state.pastDueNoDate")
    return LocalizedMessage(
        "sync.hosted.account.state.pastDue",
        mapOf("when" to relativeTime(millis)),
    )
}

/**
 * The server sends RFC 3339, with or without fractional seconds. Anything else
 * is treated as no date at all rather than rendered wrong.
 */
internal fun timestampMillis(iso8601: String): Long? = try {
    Instant.parse(iso8601).toEpochMilli()
} catch (_: DateTimeParseException) {
    null
}

/**
 * The hosted website as a person types it into a browser, for where a build
 * names it rather than linking to it: the host, and its port when the address
 * has one other than its scheme's default. The twin of `hostedWebsiteName` in
 * `src/features/sync/subscriptionState.ts`.
 */
fun hostedWebsiteName(serverUrl: String): String {
    val uri = runCatching { java.net.URI(serverUrl) }.getOrNull() ?: return serverUrl
    val host = uri.host?.takeIf { it.isNotEmpty() } ?: return serverUrl
    val defaultPort = when (uri.scheme) {
        "http" -> 80
        "https" -> 443
        else -> null
    }
    return if (uri.port == -1 || uri.port == defaultPort) host else "$host:${uri.port}"
}
