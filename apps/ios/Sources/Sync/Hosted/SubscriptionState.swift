import Foundation

/// The subscription, in words.
///
/// `status` is the server's word for the subscription that entitles the
/// account (`active`, `grace`, `on_hold`, `expired`, `revoked`), carried
/// through Rust verbatim, so this is where it becomes a sentence a person
/// reads. An unrecognized status falls back to the entitlement — the one field
/// that is always meaningful — rather than showing the raw word.
///
/// An account in a store's billing grace period says when sync stops, because
/// that is the only part of this a person can still act on. `localization` is
/// a parameter because that date is rendered relative to now.
///
/// A hand-written mirror of `src/features/sync/subscriptionState.ts`,
/// registered in `scripts/drift-registry.json`.
func subscriptionStateMessage(
    _ billing: BillingStatus,
    _ localization: Localization
) -> LocalizedMessage {
    switch billing.status {
    case "active":
        return LocalizedMessage("sync.hosted.account.state.active")
    case "grace", "on_hold":
        return pastDueMessage(billing.graceUntil, localization)
    case "expired", "revoked":
        return LocalizedMessage("sync.hosted.account.state.expired")
    case nil:
        return LocalizedMessage("sync.hosted.account.state.none")
    default:
        return billing.entitled
            ? LocalizedMessage("sync.hosted.account.state.active")
            : LocalizedMessage("sync.hosted.account.state.none")
    }
}

/// Where the subscription was bought, which is also where it is managed; `nil`
/// for an account that never subscribed. The twin of `subscriptionSourceMessage`
/// in `src/features/sync/subscriptionState.ts`.
func subscriptionSourceMessage(_ source: BillingSource?) -> LocalizedMessage? {
    switch source {
    case .web: return LocalizedMessage("sync.hosted.account.source.web")
    case .appStore: return LocalizedMessage("sync.hosted.account.source.appStore")
    case .play: return LocalizedMessage("sync.hosted.account.source.play")
    case nil: return nil
    }
}

/// The hosted website as a person types it into a browser, for where a build
/// names it rather than linking to it: the host, and its port when the address
/// has one other than its scheme's default. The twin of `hostedWebsiteName` in
/// `src/features/sync/subscriptionState.ts`.
func hostedWebsiteName(_ serverURL: String) -> String {
    guard let url = URLComponents(string: serverURL), let host = url.host, !host.isEmpty
    else { return serverURL }
    let defaultPort = ["http": 80, "https": 443][url.scheme ?? ""]
    guard let port = url.port, port != defaultPort else { return host }
    return "\(host):\(port)"
}

private func pastDueMessage(
    _ graceUntil: String?,
    _ localization: Localization
) -> LocalizedMessage {
    guard let graceUntil, let millis = timestampMillis(graceUntil) else {
        return LocalizedMessage("sync.hosted.account.state.pastDueNoDate")
    }
    return LocalizedMessage(
        "sync.hosted.account.state.pastDue",
        arguments: ["when": localization.localizedRelativeTime(millis)]
    )
}

/// The server sends RFC 3339, with or without fractional seconds. Anything
/// else is treated as no date at all rather than rendered wrong.
func timestampMillis(_ iso8601: String) -> Double? {
    for options in [
        ISO8601DateFormatter.Options([.withInternetDateTime, .withFractionalSeconds]),
        ISO8601DateFormatter.Options([.withInternetDateTime]),
    ] {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = options
        if let date = formatter.date(from: iso8601) {
            return date.timeIntervalSince1970 * 1_000
        }
    }
    return nil
}
